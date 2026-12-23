use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::mem::size_of;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    GetLastError, SetLastError, ERROR_ACCESS_DENIED, ERROR_PRIVILEGE_NOT_HELD, HANDLE, HWND, LPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::Graphics::Gdi::{
    RedrawWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetClassNameW, GetDesktopWindow, GetLayeredWindowAttributes,
    GetPropW, GetShellWindow, GetWindow, GetWindowLongPtrW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, RemovePropW,
    SetForegroundWindow, SetLayeredWindowAttributes, SetPropW, SetWindowLongPtrW, ShowWindowAsync,
    GA_ROOT, GWL_EXSTYLE, GW_OWNER, LWA_ALPHA, SW_RESTORE, SW_SHOW, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

use crate::config::localization::tr;
use crate::platform::taskbar::TaskbarList;
use crate::window::container::{HostingMode, WindowContainer};
use crate::window::events::Watch;
use crate::window::topmost;

static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct WindowIdentity {
    pub hwnd: HWND,
    pub(super) process_id: u32,
    pub(super) thread_id: u32,
}

impl WindowIdentity {
    pub fn matches(self) -> bool {
        let mut process_id = 0;
        unsafe {
            !self.hwnd.is_null()
                && self.thread_id != 0
                && self.process_id != 0
                && IsWindow(self.hwnd) != 0
                && GetWindowThreadProcessId(self.hwnd, &mut process_id) == self.thread_id
                && process_id == self.process_id
        }
    }

    pub fn matches_external(self) -> bool {
        self.process_id != unsafe { GetCurrentProcessId() } && self.matches()
    }

    pub(super) fn is_gone(self) -> bool {
        unsafe {
            if self.hwnd.is_null() || IsWindow(self.hwnd) == 0 {
                return true;
            }
            let mut process_id = 0;
            let thread_id = GetWindowThreadProcessId(self.hwnd, &mut process_id);
            // 身份读取失败不能推断窗口已销毁，令牌丢失也不属于销毁
            if thread_id == 0 || process_id == 0 {
                return IsWindow(self.hwnd) == 0;
            }
            thread_id != self.thread_id || process_id != self.process_id
        }
    }
}

#[derive(Clone, Debug)]
pub struct WindowInfo {
    pub hwnd: HWND,
    // 控制器、选择和列表快照共用只读标题，改名时替换当前快照
    pub title: Rc<str>,
    pub process_id: u32,
    pub thread_id: u32,
}

impl WindowInfo {
    pub(crate) fn identity(&self) -> WindowIdentity {
        WindowIdentity {
            hwnd: self.hwnd,
            process_id: self.process_id,
            thread_id: self.thread_id,
        }
    }
}

pub(crate) fn same_window(left: &WindowInfo, right: &WindowInfo) -> bool {
    left.identity() == right.identity()
}

// 标题未变时直接复用，保留无效 UTF-16 的替换字符语义
pub(crate) fn changed_title(previous: &str, raw: &[u16]) -> Option<Rc<str>> {
    if previous.encode_utf16().eq(raw.iter().copied()) {
        return None;
    }
    let title = String::from_utf16_lossy(raw);
    (title != previous).then(|| title.into())
}

#[test]
fn title_changes_preserve_unicode_and_distinguish_empty_from_unchanged() {
    let raw: Vec<_> = "文档 😀".encode_utf16().collect();
    let title = changed_title("Old", &raw).unwrap();
    assert_eq!(&*title, "文档 😀");
    assert!(changed_title(&title, &raw).is_none());
    assert_eq!(changed_title(&title, &[]).as_deref(), Some(""));
    assert!(changed_title("\u{fffd}", &[0xd800]).is_none());
}

#[derive(Clone, Debug)]
pub struct ChangedWindowInfo {
    pub window: WindowInfo,
    pub token: usize,
    pub transparency: u8,
    // 表示 Trans 成功请求隐藏，不是对 Explorer 当前按钮状态的查询结果
    pub taskbar_hidden: bool,
    pub container_mode: Option<HostingMode>,
    pub topmost: bool,
}

impl ChangedWindowInfo {
    pub fn matches(&self, window: &WindowInfo, token: usize) -> bool {
        self.token == token && same_window(&self.window, window)
    }

    pub fn badges_changed(&self, previous: &Self) -> bool {
        self.taskbar_hidden != previous.taskbar_hidden
            || self.container_mode != previous.container_mode
            || self.topmost != previous.topmost
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct LayeredAttributes {
    pub color_key: u32,
    pub alpha: u8,
    pub flags: u32,
}

impl LayeredAttributes {
    pub(super) fn read(hwnd: HWND) -> Result<Self, u32> {
        let mut value = Self::default();
        unsafe {
            SetLastError(0);
            if GetLayeredWindowAttributes(
                hwnd,
                &mut value.color_key,
                &mut value.alpha,
                &mut value.flags,
            ) == 0
            {
                return Err(GetLastError());
            }
        }
        Ok(value)
    }

    pub(super) fn capture(hwnd: HWND) -> Result<Self, String> {
        let error = match Self::read(hwnd) {
            Ok(value) => return Ok(value),
            Err(error) => error,
        };
        if error == ERROR_ACCESS_DENIED || error == ERROR_PRIVILEGE_NOT_HELD {
            return Err(api_error(
                tr(
                    "无法读取窗口原始分层属性",
                    "Cannot read the original layered window attributes",
                ),
                error,
            ));
        }
        Err(format!(
            "{}{}{}",
            tr("无法读取窗口原始分层属性", "Cannot read the original layered window attributes"),
            if error == 0 { String::new() } else { format!("{} {error}{}", tr("（错误", " (error"), tr("）", ")")) },
            tr("；该窗口可能使用逐像素透明，无法安全修改，已保留原状", "; the window may use per-pixel transparency and cannot be safely modified; its original state was retained")
        ))
    }

    pub(super) fn opacity(self) -> u8 {
        if self.flags & LWA_ALPHA != 0 {
            self.alpha
        } else {
            255
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Snapshot {
    layered: bool,
    attributes: Option<LayeredAttributes>,
}

#[derive(Clone)]
struct ChangedWindow {
    window: WindowInfo,
    original: Snapshot,
    token: usize,
    last_transparency: u8,
    transparency_modified: bool,
    desired_transparency: Option<u8>,
    maintenance_errors: Vec<String>,
    maintenance_failures: u8,
    next_maintenance_retry: Option<Instant>,
    taskbar_hidden: bool,
    taskbar_maintenance_enabled: bool,
    // 仅记录本工具对原窗口成功隐藏且尚未撤销的任务栏操作
    direct_taskbar_hidden: bool,
    original_topmost: Option<bool>,
    desired_topmost: Option<bool>,
}

impl ChangedWindow {
    fn marker(&self) -> WindowMarker {
        WindowMarker {
            identity: self.window.identity(),
            token: self.token,
        }
    }

    fn maintenance_is_cooling_down(&self, now: Instant) -> bool {
        self.next_maintenance_retry.is_some_and(|retry| now < retry)
    }

    fn clear_maintenance_failures(&mut self) {
        if self.maintenance_failures == 0 {
            return;
        }
        self.maintenance_errors = Vec::new();
        self.maintenance_failures = 0;
        self.next_maintenance_retry = None;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct WindowMarker {
    identity: WindowIdentity,
    token: usize,
}

impl WindowMarker {
    fn matches(self, property: &[u16]) -> bool {
        self.identity.matches()
            && unsafe { GetPropW(self.identity.hwnd, property.as_ptr()) as usize == self.token }
    }
}

#[derive(Clone, Copy)]
enum TopmostAction {
    Set(bool, topmost::SetStep),
    DisableContainer,
    Restore,
}

#[derive(Clone, Copy)]
struct PendingTopmostAction {
    token: usize,
    action: TopmostAction,
}

impl PendingTopmostAction {
    fn stops_on_failure(self, key: usize, owner: &topmost::RequestOwner) -> bool {
        // 前序调整失败仍可首次恢复，恢复请求自身失败则保留快照等待手动重试
        owner.hwnd == key
            && owner.token == self.token
            && (owner.restore.is_some() || !matches!(self.action, TopmostAction::Restore))
    }
}

#[test]
fn failed_topmost_restore_stops_only_its_own_continuation() {
    let action = PendingTopmostAction {
        token: 1,
        action: TopmostAction::Restore,
    };
    let mut owner = topmost::RequestOwner {
        hwnd: 42,
        token: 1,
        restore: None,
    };
    assert!(!action.stops_on_failure(42, &owner));
    owner.restore = Some(topmost::RestoreStep::Direct(false));
    assert!(action.stops_on_failure(42, &owner));
    assert!(!action.stops_on_failure(43, &owner));
    owner.token = 2;
    assert!(!action.stops_on_failure(42, &owner));
}

pub struct WindowController {
    changed: HashMap<usize, ChangedWindow>,
    containers: HashMap<usize, WindowContainer>,
    container_errors: HashMap<usize, String>,
    container_restores: HashSet<usize>,
    topmost_actions: HashMap<usize, PendingTopmostAction>,
    property_name: Arc<[u16]>,
    selection: Option<WindowMarker>,
    selection_property_name: Vec<u16>,
}

impl WindowController {
    pub fn new() -> Self {
        let instance = next_id();
        let process_id = unsafe { GetCurrentProcessId() };
        let property_name = format!("Trans.Owner.{process_id}.{instance}")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let selection_property_name = format!("Trans.Selection.{process_id}.{instance}")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        Self {
            changed: HashMap::new(),
            containers: HashMap::new(),
            container_errors: HashMap::new(),
            container_restores: HashSet::new(),
            topmost_actions: HashMap::new(),
            property_name,
            selection: None,
            selection_property_name,
        }
    }

    pub fn watch_selection(&mut self, window: &WindowInfo) -> Result<(), String> {
        if let Some(selection) = self.selection {
            if selection.identity == window.identity()
                && selection.matches(&self.selection_property_name)
            {
                self.validate_managed_target(window)?;
                return Ok(());
            }
        }
        self.clear_selection();
        self.validate_managed_target(window)?;
        let token = next_id();
        unsafe {
            SetLastError(0);
            if SetPropW(
                window.hwnd,
                self.selection_property_name.as_ptr(),
                token as HANDLE,
            ) == 0
            {
                return Err(api_error(
                    tr("无法标记选中窗口", "Cannot mark the selected window"),
                    GetLastError(),
                ));
            }
        }
        let selection = WindowMarker {
            identity: window.identity(),
            token,
        };
        if !selection.matches(&self.selection_property_name) {
            return Err(tr(
                "选中的窗口已关闭或发生变化，请重新选择",
                "The selected window has closed or changed; select it again",
            )
            .into());
        }
        self.selection = Some(selection);
        Ok(())
    }

    pub fn validate_selection(&self, window: &WindowInfo) -> Result<(), String> {
        self.require_selection(window)?;
        // 联动窗口脱离时要等待后台恢复置顶，保留仍持有双重标记的选择
        if self.is_detaching(window) {
            return self.tracked_window(window).map(|_| ());
        }
        self.validate_managed_target(window)
    }

    pub fn is_detaching(&self, window: &WindowInfo) -> bool {
        let key = window.hwnd as usize;
        self.topmost_actions.get(&key).is_some_and(|pending| {
            matches!(
                pending.action,
                TopmostAction::DisableContainer | TopmostAction::Restore
            ) && self.container_restores.contains(&key)
                && self.changed.get(&key).is_some_and(|tracked| {
                    tracked.token == pending.token && same_window(&tracked.window, window)
                })
        })
    }

    pub fn clear_selection(&mut self) {
        if let Some(selection) = self.selection.take() {
            if selection.matches(&self.selection_property_name) {
                unsafe {
                    RemovePropW(
                        selection.identity.hwnd,
                        self.selection_property_name.as_ptr(),
                    );
                }
            }
        }
    }

    pub fn track(&mut self, window: &WindowInfo) -> Result<(), String> {
        self.require_selection(window)?;
        self.validate_managed_target(window)?;
        let key = window.hwnd as usize;

        if let Some(previous) = self.changed.get(&key) {
            if !self.owns(previous) {
                self.forget_stale(key);
                return Err(tr("原窗口已关闭或窗口标记已失效，请刷新列表后重新选择", "The original window has closed or its marker is invalid; refresh the list and select again").into());
            }
            if !same_window(&previous.window, window) {
                return Err(tr(
                    "选中的窗口身份已变化，请刷新列表后重新选择",
                    "The selected window identity changed; refresh the list and select again",
                )
                .into());
            }
            return Ok(());
        }

        let token = next_id();
        self.require_selection(window)?;
        unsafe {
            SetLastError(0);
            if SetPropW(window.hwnd, self.property_name.as_ptr(), token as HANDLE) == 0 {
                return Err(api_error(
                    tr("无法标记目标窗口", "Cannot mark the target window"),
                    GetLastError(),
                ));
            }
        }

        let temporary = ChangedWindow {
            window: window.clone(),
            original: Snapshot {
                layered: false,
                attributes: None,
            },
            token,
            last_transparency: 0,
            transparency_modified: false,
            desired_transparency: None,
            maintenance_errors: Vec::new(),
            maintenance_failures: 0,
            next_maintenance_retry: None,
            taskbar_hidden: false,
            taskbar_maintenance_enabled: false,
            direct_taskbar_hidden: false,
            original_topmost: None,
            desired_topmost: None,
        };
        if !self.owns(&temporary) {
            self.remove_marker_if_owned(&temporary);
            return Err(tr(
                "目标窗口已关闭或发生变化，请重新选择",
                "The target window has closed or changed; select it again",
            )
            .into());
        }
        if let Err(error) = self.require_selection(window) {
            self.remove_marker_if_owned(&temporary);
            return Err(error);
        }
        let original = match snapshot(window.hwnd) {
            Ok(original) => original,
            Err(error) => {
                self.remove_marker_if_owned(&temporary);
                return Err(error);
            }
        };
        if !self.owns(&temporary) {
            self.remove_marker_if_owned(&temporary);
            return Err(tr(
                "目标窗口已关闭或发生变化，请重新选择",
                "The target window has closed or changed; select it again",
            )
            .into());
        }
        if let Err(error) = self.require_selection(window) {
            self.remove_marker_if_owned(&temporary);
            return Err(error);
        }
        self.changed.insert(
            key,
            ChangedWindow {
                original,
                last_transparency: snapshot_transparency(original),
                ..temporary
            },
        );
        Ok(())
    }

    // 返回管理令牌及本次调整前是否已经维护透明度
    pub fn apply(
        &mut self,
        window: &WindowInfo,
        transparency: u8,
    ) -> Result<(usize, bool), String> {
        if transparency > 100 {
            return Err(tr(
                "透明程度必须在 0 到 100 之间",
                "Transparency must be between 0 and 100",
            )
            .into());
        }
        self.track(window)?;
        let key = window.hwnd as usize;
        let tracked = &self.changed[&key];
        let previous = (tracked.token, tracked.desired_transparency.is_some());
        if let Some(container) = self.containers.get_mut(&key) {
            container.set_transparency(transparency)?;
            if let Some(current) = self.changed.get_mut(&key) {
                current.last_transparency = transparency;
                current.desired_transparency = Some(transparency);
                current.clear_maintenance_failures();
            }
            return Ok(previous);
        }
        let before = snapshot(window.hwnd)?;
        let requested = snapshot_with_transparency(before, transparency);

        self.require_selection(window)?;
        // 同一刻度可能连续收到拖动和松开通知，仍以目标的实际分层属性为准
        if tracked.desired_transparency == Some(transparency) && before == requested {
            self.require_owned(tracked)?;
            let current = self.changed.get_mut(&key).expect("已登记窗口");
            current.last_transparency = transparency;
            current.clear_maintenance_failures();
            return Ok(previous);
        }
        let marker = tracked.marker();
        if let Err(error) =
            self.write_with_rollback(marker, tracked.transparency_modified, before, requested)
        {
            if !marker.matches(&self.property_name) {
                self.changed.remove(&key);
                return Err(format!(
                    "{error}{}",
                    tr(
                        "；原窗口已关闭或窗口标记已失效",
                        "; the original window has closed or its marker is invalid"
                    )
                ));
            }
            return Err(error);
        }
        if let Some(tracked) = self.current_mut(marker) {
            tracked.last_transparency = transparency;
            tracked.desired_transparency = Some(transparency);
            tracked.clear_maintenance_failures();
        }
        Ok(previous)
    }

    pub fn set_container_mode(
        &mut self,
        window: &WindowInfo,
        mode: Option<HostingMode>,
    ) -> Result<(), String> {
        self.set_container_mode_after(window, mode, &[])
    }

    fn set_container_mode_after(
        &mut self,
        window: &WindowInfo,
        mode: Option<HostingMode>,
        completed: &[topmost::Completion],
    ) -> Result<(), String> {
        let tracked = self.tracked_window(window)?.clone();
        let key = window.hwnd as usize;
        if self.topmost_actions.contains_key(&key) {
            return Err(topmost::pending_message());
        }
        if mode.is_some() == self.containers.contains_key(&key) {
            return Ok(());
        }
        let Some(mode) = mode else {
            if !self.detach_container(key, completed)? {
                self.defer_topmost(key, TopmostAction::DisableContainer);
                return Ok(());
            }
            if window.identity().is_gone() {
                self.changed.remove(&key);
                return Ok(());
            }
            // 宿主已释放，先恢复原窗口的操作记录，再应用容器中的隐藏选择
            if let Some(current) = self.changed.get_mut(&key) {
                current.taskbar_hidden = current.direct_taskbar_hidden;
                current.taskbar_maintenance_enabled = current.direct_taskbar_hidden;
            }
            let transparency_restored: Result<(), String> = (|| {
                self.require_owned(&tracked)?;
                if let Some(percent) = tracked.desired_transparency {
                    let before = snapshot(window.hwnd)?;
                    self.write_snapshot(
                        tracked.marker(),
                        snapshot_with_transparency(before, percent),
                    )?;
                    if let Some(current) = self.changed.get_mut(&key) {
                        current.last_transparency = percent;
                        current.clear_maintenance_failures();
                    }
                }
                Ok(())
            })();
            let taskbar_restored = self.set_taskbar_hidden(window, tracked.taskbar_hidden);
            let topmost_restored = if let Some(enabled) = tracked.desired_topmost {
                self.apply_topmost(&tracked, enabled, None)
            } else {
                Ok(())
            };
            let errors: Vec<_> = [transparency_restored, taskbar_restored, topmost_restored]
                .into_iter()
                .filter_map(Result::err)
                .collect();
            let restored = if errors.is_empty() {
                Ok(())
            } else {
                Err(errors.join("\n"))
            };
            if restored.is_err() && window.identity().is_gone() {
                self.changed.remove(&key);
                return Ok(());
            }
            return restored;
        };
        validate_target(window)?;
        self.require_owned(&tracked)?;
        // 直接模式的分层位只在目标真正进入隐藏宿主后撤销，避免外层准备期间闪回不透明
        let remove_direct_layer = tracked.transparency_modified && !tracked.original.layered;
        let percent = match WindowContainer::attach(
            window,
            &self.property_name,
            tracked.token,
            tracked.desired_transparency,
            mode,
            remove_direct_layer,
        ) {
            Ok(container) => {
                let percent = container.transparency();
                self.containers.insert(key, container);
                percent
            }
            Err(error) => {
                if let Some(container) = error.container {
                    // 回滚未完成的宿主也登记，确保退出前仍有可重试的脱离入口
                    self.containers.insert(key, container);
                    self.container_restores.insert(key);
                }
                return Err(error.message);
            }
        };
        if let Some(current) = self.changed.get_mut(&key) {
            // 自动托管只显示原透明度，未调节时退出应保留原始字节和分层标志
            current.last_transparency = percent;
            current.clear_maintenance_failures();
        }
        self.container_errors.remove(&key);
        if let Some(enabled) = tracked.desired_topmost {
            self.apply_topmost(&tracked, enabled, None)?;
        }
        if tracked.taskbar_hidden {
            TaskbarList::new()?.set_hidden(self.containers[&key].hwnd()?, true)?;
        }
        Ok(())
    }

    pub fn container_mode(&self, window: &WindowInfo) -> Option<HostingMode> {
        let current = self.containers.get(&(window.hwnd as usize))?;
        self.changed
            .get(&(window.hwnd as usize))
            .filter(|tracked| same_window(&tracked.window, window))
            .map(|_| current.mode())
    }

    pub fn available_mode(&self, window: &WindowInfo) -> Result<HostingMode, String> {
        let tracked = self.tracked_window(window)?;
        let mode = WindowContainer::available_mode(window.identity())?;
        self.require_owned(tracked)?;
        Ok(mode)
    }

    pub fn transparency_of(&self, window: &WindowInfo) -> Result<u8, String> {
        if let Some(container) = self.containers.get(&(window.hwnd as usize)) {
            self.tracked_window(window)?;
            return Ok(container.transparency());
        }
        transparency_of(window)
    }

    pub fn sync_containers(&mut self) -> Vec<String> {
        let keys: Vec<_> = self.containers.keys().copied().collect();
        keys.into_iter()
            .filter_map(|key| self.sync_container(key))
            .collect()
    }

    fn sync_container(&mut self, key: usize) -> Option<String> {
        let container = self.containers.get_mut(&key)?;
        let result = if self
            .changed
            .get(&key)
            .is_some_and(|tracked| !tracked.window.identity().matches())
        {
            match self.detach_container(key, &[]) {
                Ok(true) => {
                    self.changed.remove(&key);
                    return None;
                }
                Ok(false) => return None,
                Err(error) => Err(error),
            }
        } else if self.container_restores.contains(&key) {
            return None;
        } else {
            container.sync()
        };
        match result {
            Ok(()) => {
                self.container_errors.remove(&key);
                None
            }
            Err(error) if self.container_errors.get(&key) == Some(&error) => None,
            Err(error) => {
                self.container_errors.insert(key, error.clone());
                Some(error)
            }
        }
    }

    fn detach_container(
        &mut self,
        key: usize,
        completed: &[topmost::Completion],
    ) -> Result<bool, String> {
        // 一旦开始脱离，失败时也不能继续自动同步旧宿主状态
        self.container_restores.insert(key);
        if let Some(container) = self.containers.get_mut(&key) {
            if let Err(error) = container.detach(completed) {
                if container.has_pending_topmost() {
                    return Ok(false);
                }
                return Err(error);
            }
        }
        self.containers.remove(&key);
        self.container_errors.remove(&key);
        self.container_restores.remove(&key);
        Ok(true)
    }

    fn validate_managed_target(&self, window: &WindowInfo) -> Result<(), String> {
        if let Some(container) = self.containers.get(&(window.hwnd as usize)) {
            self.tracked_window(window)?;
            self.require_container_ready(window.hwnd as usize)?;
            if container.is_attached() {
                return Ok(());
            }
            return Err(tr(
                "容器状态已变化，请先取消独立容器后重试",
                "The container state changed; exit the independent container and retry",
            )
            .into());
        }
        validate_target(window)
    }

    fn require_container_ready(&self, key: usize) -> Result<(), String> {
        if self.container_restores.contains(&key) {
            return Err(tr("此容器尚未完成恢复，请先退出容器或移除该窗口后重试", "This container is awaiting recovery; exit the container or remove the window before retrying").into());
        }
        Ok(())
    }

    fn forget_stale(&mut self, key: usize) {
        // 容器恢复对象只能在安全脱离或原目标销毁后移除
        if !self.containers.contains_key(&key) {
            self.changed.remove(&key);
        }
    }

    fn taskbar_window(&self, tracked: &ChangedWindow) -> Result<HWND, String> {
        self.containers
            .get(&(tracked.window.hwnd as usize))
            .map_or(Ok(tracked.window.hwnd), WindowContainer::hwnd)
    }

    pub fn event_targets(&self) -> impl Iterator<Item = (HWND, Watch)> + '_ {
        self.changed.iter().filter_map(move |(key, tracked)| {
            let container = self.containers.get(key);
            if container.is_none() && !self.owns(tracked) {
                return None;
            }
            let active = !self.container_restores.contains(key);
            let watch = Watch {
                token: tracked.token,
                container: container.is_some(),
                hidden_child: active && container.is_some_and(WindowContainer::awaiting_child_show),
                transparency: active
                    && container.is_none()
                    && tracked.desired_transparency.is_some(),
                taskbar: active && tracked.taskbar_hidden && tracked.taskbar_maintenance_enabled,
            };
            Some((tracked.window.hwnd, watch))
        })
    }

    // 位置或标题事件也可能伴随显示状态变化，及时启停隐藏子窗的复核
    pub fn maintain_window(
        &mut self,
        hwnd: HWND,
        token: usize,
        failures: &mut Vec<String>,
    ) -> bool {
        let key = hwnd as usize;
        if let Some(container) = self.containers.get(&key) {
            if self
                .changed
                .get(&key)
                .is_none_or(|tracked| tracked.token != token)
            {
                return false;
            }
            let hidden = container.awaiting_child_show();
            failures.extend(self.sync_container(key));
            return self
                .containers
                .get(&key)
                .is_none_or(|current| current.awaiting_child_show() != hidden);
        }
        self.maintain_transparency(hwnd, token, failures);
        false
    }

    fn maintain_transparency(&mut self, hwnd: HWND, token: usize, failures: &mut Vec<String>) {
        let key = hwnd as usize;
        let Some(tracked) = self
            .changed
            .get(&key)
            .filter(|tracked| tracked.token == token && tracked.desired_transparency.is_some())
        else {
            return;
        };
        if !self.owns(tracked) {
            self.changed.remove(&key);
            return;
        }
        if !is_visible_restored(hwnd) {
            return;
        }
        if tracked.maintenance_is_cooling_down(Instant::now()) {
            return;
        }
        let transparency = tracked.desired_transparency.expect("已设置透明度目标");
        let before =
            match validate_target(&tracked.window).and_then(|_| snapshot(tracked.window.hwnd)) {
                Ok(before) => before,
                Err(error) => {
                    if self.owns(tracked) {
                        if is_visible_restored(hwnd) {
                            self.record_maintenance_failure(tracked.marker(), error, failures);
                        }
                    } else {
                        self.changed.remove(&key);
                    }
                    return;
                }
            };
        if !self.owns(tracked) {
            self.changed.remove(&key);
            return;
        }
        // 自动维护只处理仍在显示的窗口，隐藏或最小化不改变目标与冷却
        if !is_visible_restored(hwnd) {
            return;
        }
        // 只校正用户明确设置过的透明度，不使用列表读数作为维护目标
        if snapshot_alpha(before) == transparency_alpha(transparency) {
            if let Some(current) = self.changed.get_mut(&key) {
                current.last_transparency = snapshot_transparency(before);
                current.clear_maintenance_failures();
            }
            return;
        }
        let marker = tracked.marker();
        let requested = snapshot_with_transparency(before, transparency);
        if let Err(error) =
            self.write_with_rollback(marker, tracked.transparency_modified, before, requested)
        {
            if marker.matches(&self.property_name) {
                self.record_maintenance_failure(marker, error, failures);
            } else {
                self.changed.remove(&key);
            }
            return;
        }
        if let Some(current) = self.current_mut(marker) {
            current.last_transparency = transparency;
            current.clear_maintenance_failures();
        }
    }

    // 返回前台激活是否被 Windows 接受，窗口显示请求可能异步完成
    pub fn activate(&self, window: &WindowInfo) -> Result<bool, String> {
        let tracked = self.tracked_window(window)?;
        self.require_container_ready(window.hwnd as usize)?;
        if let Some(container) = self.containers.get(&(window.hwnd as usize)) {
            let activated = container.activate()?;
            if tracked.taskbar_hidden && tracked.taskbar_maintenance_enabled {
                TaskbarList::new()?.set_hidden(container.hwnd()?, true)?;
            }
            return Ok(activated);
        }
        unsafe {
            let command = if IsIconic(window.hwnd) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            };
            SetLastError(0);
            if ShowWindowAsync(window.hwnd, command) == 0 {
                return Err(api_error(
                    tr("无法显示目标窗口", "Cannot show the target window"),
                    GetLastError(),
                ));
            }
        }
        self.require_owned(tracked)?;
        let activated = unsafe { SetForegroundWindow(window.hwnd) != 0 };
        if tracked.taskbar_hidden && tracked.taskbar_maintenance_enabled {
            let taskbar = TaskbarList::new()?;
            self.require_owned(tracked)?;
            taskbar.set_hidden(window.hwnd, true)?;
        }
        self.require_owned(tracked)?;
        Ok(activated)
    }

    pub fn is_topmost(&self, window: &WindowInfo) -> Result<bool, String> {
        let tracked = self.tracked_window(window)?;
        if self.topmost_actions.contains_key(&(window.hwnd as usize)) {
            return Err(topmost::pending_message());
        }
        self.observed_topmost(tracked)
    }

    fn observed_topmost(&self, tracked: &ChangedWindow) -> Result<bool, String> {
        self.require_owned(tracked)?;
        let window = &tracked.window;
        self.require_container_ready(window.hwnd as usize)?;
        let topmost = if let Some(container) = self.containers.get(&(window.hwnd as usize)) {
            container.is_topmost()?
        } else {
            window_is_topmost(window.hwnd)?
        };
        self.require_owned(tracked)?;
        Ok(topmost)
    }

    pub fn set_topmost(&mut self, window: &WindowInfo, enabled: bool) -> Result<(), String> {
        let tracked = self.tracked_window(window)?.clone();
        let key = window.hwnd as usize;
        if self.topmost_actions.contains_key(&key) {
            return Err(topmost::pending_message());
        }
        let original = self.observed_topmost(&tracked)?;
        // 写入前保存恢复快照，失败或部分生效时也能通过恢复操作撤销
        if let Some(current) = self.changed.get_mut(&key) {
            current.original_topmost.get_or_insert(original);
        }
        self.apply_topmost(&tracked, enabled, None)
    }

    fn apply_topmost(
        &mut self,
        tracked: &ChangedWindow,
        enabled: bool,
        completed: Option<topmost::SetStep>,
    ) -> Result<(), String> {
        use topmost::SetStep;
        self.require_owned(tracked)?;
        let key = tracked.window.hwnd as usize;
        self.require_container_ready(key)?;
        let pending = if let Some(container) = self.containers.get(&key) {
            container.set_topmost(enabled, completed)?
        } else if completed.is_some() {
            topmost::confirm(tracked.window.hwnd, enabled)?;
            None
        } else {
            let complete = topmost::request(
                tracked.window.hwnd,
                enabled,
                None,
                topmost::Authority::new(
                    tracked.window.identity(),
                    &self.property_name,
                    tracked.token,
                ),
            )?;
            (!complete).then_some(SetStep::Window)
        };
        self.require_owned(tracked)?;
        if let Some(step) = pending {
            self.defer_topmost(key, TopmostAction::Set(enabled, step));
        } else if let Some(current) = self.changed.get_mut(&key) {
            current.desired_topmost = Some(enabled);
        }
        Ok(())
    }

    pub fn finish_topmost_requests(&mut self) -> Vec<String> {
        let completed = topmost::take_completed();
        if completed.is_empty() {
            return Vec::new();
        }
        let mut errors: Vec<_> = completed
            .iter()
            .filter_map(|(_, result)| result.as_ref().err().cloned())
            .collect();
        let actions = std::mem::take(&mut self.topmost_actions);
        for (key, pending_action) in actions {
            let Some(tracked) = self
                .changed
                .get(&key)
                .filter(|tracked| tracked.token == pending_action.token)
                .cloned()
            else {
                continue;
            };
            let pending = topmost::is_pending(tracked.window.hwnd)
                || self
                    .containers
                    .get(&key)
                    .is_some_and(WindowContainer::has_pending_topmost);
            if pending {
                self.topmost_actions.insert(key, pending_action);
                continue;
            }
            if completed.iter().any(|(owner, result)| {
                result.is_err() && pending_action.stops_on_failure(key, owner)
            }) {
                continue;
            }
            let result = match pending_action.action {
                TopmostAction::Set(enabled, step) => {
                    self.apply_topmost(&tracked, enabled, Some(step))
                }
                TopmostAction::DisableContainer => {
                    self.set_container_mode_after(&tracked.window, None, &completed)
                }
                TopmostAction::Restore => self.restore_tracked(&tracked, &completed).map(|_| ()),
            };
            if let Err(error) = result {
                errors.push(error);
            }
        }
        errors
    }

    fn defer_topmost(&mut self, key: usize, action: TopmostAction) {
        if let Some(tracked) = self.changed.get(&key) {
            self.topmost_actions.insert(
                key,
                PendingTopmostAction {
                    token: tracked.token,
                    action,
                },
            );
        }
    }

    pub fn set_taskbar_hidden(&mut self, window: &WindowInfo, hidden: bool) -> Result<(), String> {
        let tracked = self.tracked_window(window)?;
        let key = window.hwnd as usize;
        self.require_container_ready(key)?;
        let container_mode = self.containers.contains_key(&key);
        if !hidden && !tracked.taskbar_hidden {
            return Ok(());
        }
        if hidden && !container_mode && !tracked.direct_taskbar_hidden {
            validate_taskbar_candidate(window)?;
        }
        let taskbar = TaskbarList::new()?;
        self.require_owned(tracked)?;
        taskbar.set_hidden(self.taskbar_window(tracked)?, hidden)?;
        self.require_owned(tracked)?;
        if let Some(current) = self.changed.get_mut(&key) {
            if !container_mode {
                current.direct_taskbar_hidden = hidden;
            }
            current.taskbar_hidden = hidden;
            current.taskbar_maintenance_enabled = hidden;
        }
        Ok(())
    }

    pub fn is_taskbar_hidden(&self, window: &WindowInfo) -> bool {
        self.changed
            .get(&(window.hwnd as usize))
            .is_some_and(|tracked| {
                tracked.taskbar_hidden && same_window(&tracked.window, window) && self.owns(tracked)
            })
    }

    pub fn reapply_taskbar_hidden(&mut self) -> Vec<String> {
        let mut pending: Vec<_> = self
            .changed
            .values()
            .filter(|tracked| tracked.taskbar_hidden && tracked.taskbar_maintenance_enabled)
            .map(|tracked| (tracked.window.hwnd, tracked.token))
            .collect();
        pending.sort_unstable_by_key(|&(_, token)| token);
        self.maintain_taskbar_hidden(&pending, false)
    }

    // 同一轮事件只创建一个任务栏接口，初始化及每次调用后均重新验证窗口身份
    pub fn maintain_taskbar_hidden(
        &mut self,
        pending: &[(HWND, usize)],
        visible_only: bool,
    ) -> Vec<String> {
        let mut failures = Vec::new();
        let mut taskbar = None;
        for &(hwnd, token) in pending {
            let key = hwnd as usize;
            let Some(tracked) = self.changed.get(&key).filter(|tracked| {
                tracked.token == token
                    && tracked.taskbar_hidden
                    && tracked.taskbar_maintenance_enabled
                    && !self.container_restores.contains(&key)
            }) else {
                continue;
            };
            if !self.owns(tracked) {
                self.forget_stale(key);
                continue;
            }
            let report = |error: String| {
                format!(
                    "PID {} / HWND 0x{key:X}：{error}",
                    tracked.window.process_id
                )
            };
            let mut target = match self.taskbar_window(tracked) {
                Ok(target) => target,
                Err(error) => {
                    failures.push(report(error));
                    continue;
                }
            };
            if visible_only && !is_visible_restored(target) {
                continue;
            }
            let bar = if let Some(bar) = &taskbar {
                bar
            } else {
                let bar = match TaskbarList::new() {
                    Ok(bar) => taskbar.insert(bar),
                    Err(error) => {
                        failures.push(error);
                        break;
                    }
                };
                if !self.owns(tracked) {
                    self.forget_stale(key);
                    continue;
                }
                // COM 初始化可能重入消息处理，重新取得当前宿主
                target = match self.taskbar_window(tracked) {
                    Ok(target) => target,
                    Err(error) => {
                        failures.push(report(error));
                        continue;
                    }
                };
                if visible_only && !is_visible_restored(target) {
                    continue;
                }
                bar
            };
            if let Err(error) = bar.set_hidden(target, true) {
                failures.push(report(error));
            }
            if !self.owns(tracked) {
                self.forget_stale(key);
            }
        }
        failures
    }

    pub fn restore(&mut self, window: &WindowInfo) -> Result<(), String> {
        let key = window.hwnd as usize;
        let Some(tracked) = self.changed.get(&key).cloned() else {
            return Ok(());
        };
        if !self.owns(&tracked) && !self.containers.contains_key(&key) {
            self.forget_stale(key);
            return Err(tr("原窗口已关闭或窗口标记已失效，已清理旧记录", "The original window has closed or its marker is invalid; the stale record was removed").into());
        }
        if !same_window(&tracked.window, window) {
            return Err(tr(
                "选中的窗口身份与已修改窗口不一致，请刷新列表",
                "The selected window does not match the modified window; refresh the list",
            )
            .into());
        }
        if self.restore_tracked(&tracked, &[])? {
            Ok(())
        } else {
            Err(topmost::pending_message())
        }
    }

    pub fn restore_all(&mut self) -> Vec<String> {
        let pending: Vec<_> = self.changed.keys().copied().collect();
        let mut failures = Vec::new();
        for key in pending {
            let Some(tracked) = self.changed.get(&key) else {
                continue;
            };
            if !self.owns(tracked) && !self.containers.contains_key(&key) {
                // 关闭窗口的属性会随窗口销毁，不能对复用该句柄的新窗口写入
                self.forget_stale(key);
                continue;
            }
            let tracked = tracked.clone();
            if let Err(error) = self.restore_tracked(&tracked, &[]) {
                failures.push(format!(
                    "PID {} / HWND 0x{:X}：{error}",
                    tracked.window.process_id, tracked.window.hwnd as usize
                ));
            }
        }
        failures
    }

    pub fn changed_windows(&mut self) -> Vec<ChangedWindowInfo> {
        let mut windows: Vec<_> = self
            .changed
            .values()
            .map(|tracked| ChangedWindowInfo {
                window: tracked.window.clone(),
                token: tracked.token,
                transparency: tracked.last_transparency,
                taskbar_hidden: tracked.taskbar_hidden,
                container_mode: None,
                topmost: false,
            })
            .collect();
        // 直接在返回的列表上排序和清理，不再分配一份令牌与句柄数组
        windows.sort_unstable_by_key(|row| row.token);
        windows.retain_mut(|row| self.refresh_row(row));
        // 最后一个目标移除后，释放批量管理窗口时增长的容量
        if windows.is_empty() && self.changed.capacity() != 0 {
            self.changed.shrink_to_fit();
            self.containers.shrink_to_fit();
            self.container_errors.shrink_to_fit();
            self.container_restores.shrink_to_fit();
            self.topmost_actions.shrink_to_fit();
            windows.shrink_to_fit();
        }
        windows
    }

    pub fn refresh_row(&mut self, row: &mut ChangedWindowInfo) -> bool {
        let key = row.window.hwnd as usize;
        let Some(tracked) = self.changed.get(&key) else {
            return false;
        };
        if !row.matches(&tracked.window, tracked.token) {
            return false;
        }
        row.taskbar_hidden = tracked.taskbar_hidden;
        row.transparency = tracked.last_transparency;
        row.topmost = false;
        let container = self.containers.get(&key);
        row.container_mode = container.map(WindowContainer::mode);
        // 读快照前后都核对身份和标记，失效的容器保留恢复记录，不采纳复用句柄的新标题
        if !self.owns(tracked) {
            self.forget_stale(key);
            return row.container_mode.is_some();
        }
        let active_host = container.filter(|_| !self.container_restores.contains(&key));
        let title = read_title_change(&tracked.window);
        if let Some(container) = container {
            row.topmost = active_host.is_some_and(|host| host.is_topmost().unwrap_or(false));
            row.transparency = container.transparency();
        } else if let Ok(style) = extended_style(row.window.hwnd) {
            // 列表只读快照共用一次样式读取，实际写入仍重新验证窗口和样式
            row.topmost = style & WS_EX_TOPMOST as isize != 0;
            if validate_target(&row.window).is_ok() {
                if let Ok(current) = snapshot_for_style(row.window.hwnd, style) {
                    row.transparency = snapshot_transparency(current);
                }
            }
        }
        if !self.owns(tracked) {
            self.forget_stale(key);
            return row.container_mode.is_some();
        }
        if let Some(host) = active_host {
            host.sync_title(title.as_ref().unwrap_or(&tracked.window.title));
        }
        if title.is_none() && !Rc::ptr_eq(&row.window.title, &tracked.window.title) {
            row.window.title.clone_from(&tracked.window.title);
        }
        if title.is_some() || tracked.last_transparency != row.transparency {
            let current = self.changed.get_mut(&key).expect("已登记窗口");
            if let Some(title) = title {
                current.window.title = Rc::clone(&title);
                row.window.title = title;
            }
            current.last_transparency = row.transparency;
        }
        true
    }

    pub fn is_empty(&self) -> bool {
        self.changed.is_empty()
    }

    pub fn len(&self) -> usize {
        self.changed.len()
    }

    pub fn has_changed_windows(&self) -> bool {
        self.changed
            .iter()
            .any(|(key, tracked)| self.owns(tracked) || self.containers.contains_key(key))
    }

    // 搜索只排除当前登记的身份，实际选中时仍重新核验窗口和所有权标记
    pub fn contains_identity(&self, identity: WindowIdentity) -> bool {
        self.changed
            .get(&(identity.hwnd as usize))
            .is_some_and(|tracked| tracked.window.identity() == identity)
    }

    pub fn is_changed(&self, window: &WindowInfo) -> bool {
        self.changed
            .get(&(window.hwnd as usize))
            .is_some_and(|tracked| {
                same_window(&tracked.window, window)
                    && (self.owns(tracked) || self.containers.contains_key(&(window.hwnd as usize)))
            })
    }

    fn restore_tracked(
        &mut self,
        tracked: &ChangedWindow,
        completed: &[topmost::Completion],
    ) -> Result<bool, String> {
        let key = tracked.window.hwnd as usize;
        if let Some(current) = self.changed.get_mut(&(tracked.window.hwnd as usize)) {
            if current.token == tracked.token && same_window(&current.window, &tracked.window) {
                // 恢复请求立即撤销自动维护，失败时也不能重新施加透明度或隐藏任务栏
                current.desired_transparency = None;
                current.desired_topmost = None;
                current.taskbar_maintenance_enabled = false;
                current.clear_maintenance_failures();
            }
        }
        // 必须先将外部窗口移出宿主，失败时保留容器和恢复记录
        if topmost::is_pending(tracked.window.hwnd)
            || self
                .containers
                .get(&key)
                .is_some_and(WindowContainer::has_pending_topmost)
            || !self.detach_container(key, completed)?
        {
            self.defer_topmost(key, TopmostAction::Restore);
            return Ok(false);
        }
        if tracked.window.identity().is_gone() {
            self.changed.remove(&(tracked.window.hwnd as usize));
            return Ok(true);
        }
        let restored = (|| {
            let transparency_error = if tracked.transparency_modified {
                self.write_snapshot(tracked.marker(), tracked.original)
                    .err()
            } else {
                None
            };
            let taskbar_error = self.restore_taskbar(tracked).err();
            let topmost = if let Some(original) = tracked.original_topmost {
                self.require_owned(tracked)?;
                let restored = topmost::restore(
                    tracked.window.identity(),
                    &self.property_name,
                    tracked.token,
                    topmost::RestoreStep::Direct(original),
                    completed,
                );
                self.require_owned(tracked)?;
                restored
            } else {
                Ok(true)
            };
            let pending = matches!(topmost, Ok(false));
            if pending {
                self.defer_topmost(key, TopmostAction::Restore);
            }
            let errors: Vec<_> = [transparency_error, taskbar_error, topmost.err()]
                .into_iter()
                .flatten()
                .collect();
            if !errors.is_empty() {
                return Err(errors.join(tr("；", "; ")));
            }
            if !pending {
                self.remove_marker(tracked)?;
            }
            Ok(!pending)
        })();
        // 还原期间原目标可能自行销毁，只清理旧记录，不接管新建窗口
        if matches!(restored, Ok(true)) || tracked.window.identity().is_gone() {
            self.changed.remove(&(tracked.window.hwnd as usize));
            Ok(true)
        } else {
            restored
        }
    }

    fn restore_taskbar(&mut self, tracked: &ChangedWindow) -> Result<(), String> {
        // 只隐藏过宿主时不修改原窗口，原窗口隐藏记录不受宿主显示状态影响
        if tracked.direct_taskbar_hidden {
            let taskbar = TaskbarList::new()?;
            self.require_owned(tracked)?;
            taskbar.set_hidden(tracked.window.hwnd, false)?;
            self.require_owned(tracked)?;
        }
        if let Some(current) = self.changed.get_mut(&(tracked.window.hwnd as usize)) {
            current.direct_taskbar_hidden = false;
            current.taskbar_hidden = false;
            current.taskbar_maintenance_enabled = false;
        }
        Ok(())
    }

    fn tracked_window(&self, window: &WindowInfo) -> Result<&ChangedWindow, String> {
        let tracked = self.changed.get(&(window.hwnd as usize)).ok_or(tr(
            "该窗口不在已调整列表中，请刷新列表后重试",
            "The window is not in the managed list; refresh the list and try again",
        ))?;
        if !same_window(&tracked.window, window) {
            return Err(tr(
                "目标窗口身份已变化，请刷新列表后重试",
                "The target window identity changed; refresh the list and try again",
            )
            .into());
        }
        self.require_owned(tracked)?;
        Ok(tracked)
    }

    fn owns(&self, tracked: &ChangedWindow) -> bool {
        tracked.marker().matches(&self.property_name)
    }

    fn require_selection(&self, window: &WindowInfo) -> Result<(), String> {
        if self.selection.is_some_and(|selection| {
            selection.identity == window.identity()
                && selection.matches(&self.selection_property_name)
        }) {
            Ok(())
        } else {
            Err(tr("选中的窗口已关闭、发生变化或选择标记已失效，请重新选择窗口后调整", "The selected window has closed, changed, or lost its selection marker; select it again before adjusting").into())
        }
    }

    fn require_owned(&self, tracked: &ChangedWindow) -> Result<(), String> {
        self.require_marker(tracked.marker())
    }

    fn require_marker(&self, marker: WindowMarker) -> Result<(), String> {
        if marker.matches(&self.property_name) {
            Ok(())
        } else {
            Err(tr(
                "目标窗口已关闭或窗口标记已失效，已停止修改",
                "The target window has closed or its marker is invalid; changes were stopped",
            )
            .into())
        }
    }

    fn current_mut(&mut self, marker: WindowMarker) -> Option<&mut ChangedWindow> {
        self.changed
            .get_mut(&(marker.identity.hwnd as usize))
            .filter(|current| current.marker() == marker)
    }

    fn record_maintenance_failure(
        &mut self,
        marker: WindowMarker,
        error: String,
        failures: &mut Vec<String>,
    ) {
        let Some(current) = self.current_mut(marker) else {
            return;
        };
        // 消息去重不影响退避，重复失败仍按次数延长暂停时间
        current.maintenance_failures = current.maintenance_failures.saturating_add(1);
        let delay = match current.maintenance_failures {
            1 => 2,
            2 => 4,
            3 => 8,
            4 => 16,
            _ => 30,
        };
        current.next_maintenance_retry = Some(Instant::now() + Duration::from_secs(delay));
        if !current.maintenance_errors.contains(&error) {
            failures.push(format!(
                "PID {} / HWND 0x{:X}：{error}",
                marker.identity.process_id, marker.identity.hwnd as usize
            ));
            current.maintenance_errors.push(error);
        }
    }

    // 拖动和自动维护共用本次写入前的快照，不覆盖首次登记时的恢复状态
    fn write_with_rollback(
        &mut self,
        marker: WindowMarker,
        modified_before: bool,
        before: Snapshot,
        requested: Snapshot,
    ) -> Result<(), String> {
        let Err(error) = self.write_snapshot(marker, requested) else {
            return Ok(());
        };
        if !marker.matches(&self.property_name) {
            return Err(error);
        }
        match self.write_snapshot(marker, before) {
            Ok(()) => {
                if let Some(current) = self.current_mut(marker) {
                    current.transparency_modified = modified_before;
                }
                Err(error)
            }
            Err(rollback_error) => Err(format!(
                "{error}{}{rollback_error}{}",
                tr("；回滚失败：", "; rollback failed: "),
                tr(
                    "。已保留原始状态，可再次点击恢复",
                    ". The original state was retained; click Restore to retry"
                )
            )),
        }
    }

    fn write_snapshot(&mut self, marker: WindowMarker, desired: Snapshot) -> Result<(), String> {
        self.require_marker(marker)?;
        let hwnd = marker.identity.hwnd;
        let current_style = extended_style(hwnd)?;
        let layered_bit = WS_EX_LAYERED as isize;
        let desired_style = if desired.layered {
            current_style | layered_bit
        } else {
            current_style & !layered_bit
        };
        let style_changed = current_style != desired_style;
        if style_changed {
            self.require_marker(marker)?;
            set_extended_style(hwnd, desired_style)?;
            if let Some(current) = self.current_mut(marker) {
                current.transparency_modified = true;
            }
        }
        if let Some(attributes) = desired.attributes {
            self.require_marker(marker)?;
            unsafe {
                SetLastError(0);
                if SetLayeredWindowAttributes(
                    hwnd,
                    attributes.color_key,
                    attributes.alpha,
                    attributes.flags,
                ) == 0
                {
                    return Err(api_error(
                        tr("无法设置窗口透明度", "Cannot set window transparency"),
                        GetLastError(),
                    ));
                }
            }
            if !style_changed {
                if let Some(current) = self.current_mut(marker) {
                    current.transparency_modified = true;
                }
            }
        }
        if style_changed && !desired.layered {
            self.require_marker(marker)?;
            unsafe {
                SetLastError(0);
                if RedrawWindow(
                    hwnd,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    RDW_ERASE | RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN,
                ) == 0
                {
                    return Err(api_error(
                        tr("无法请求窗口重绘", "Cannot request a window redraw"),
                        GetLastError(),
                    ));
                }
            }
        }
        self.require_marker(marker)
    }

    fn remove_marker(&self, tracked: &ChangedWindow) -> Result<(), String> {
        self.require_owned(tracked)?;
        unsafe {
            SetLastError(0);
            let removed = RemovePropW(tracked.window.hwnd, self.property_name.as_ptr());
            if removed as usize != tracked.token {
                return Err(api_error(
                    tr("无法清理窗口标记", "Cannot remove the window marker"),
                    GetLastError(),
                ));
            }
        }
        Ok(())
    }

    fn remove_marker_if_owned(&self, tracked: &ChangedWindow) {
        if self.owns(tracked) {
            unsafe {
                RemovePropW(tracked.window.hwnd, self.property_name.as_ptr());
            }
        }
    }
}

impl Default for WindowController {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for WindowController {
    fn drop(&mut self) {
        self.clear_selection();
        let _ = self.restore_all();
    }
}

pub fn enumerate_windows() -> Vec<WindowInfo> {
    let mut windows = Vec::<WindowInfo>::new();
    unsafe {
        EnumWindows(
            Some(collect_window),
            &mut windows as *mut Vec<WindowInfo> as LPARAM,
        );
    }
    windows.sort_by_cached_key(|window| {
        (
            window.title.to_lowercase(),
            window.process_id,
            window.hwnd as usize,
        )
    });
    windows
}

unsafe extern "system" fn collect_window(hwnd: HWND, parameter: LPARAM) -> i32 {
    if let Some(window) = describe_window(hwnd) {
        let windows = &mut *(parameter as *mut Vec<WindowInfo>);
        windows.push(window);
    }
    1
}

pub fn describe_window(hwnd: HWND) -> Option<WindowInfo> {
    let mut buffer = [0u16; 1024];
    let (identity, title) = window_candidate(hwnd, &mut buffer)?;
    Some(WindowInfo {
        hwnd,
        title: String::from_utf16_lossy(title).into(),
        process_id: identity.process_id,
        thread_id: identity.thread_id,
    })
}

// 准星预览只需要身份信息，保留与搜索候选相同的窗口和标题筛选
pub(crate) fn picker_target(hwnd: HWND) -> Option<WindowIdentity> {
    window_candidate(hwnd, &mut [0u16; 1024]).map(|(identity, _)| identity)
}

fn window_candidate(hwnd: HWND, title: &mut [u16; 1024]) -> Option<(WindowIdentity, &[u16])> {
    unsafe {
        if hwnd.is_null() || IsWindow(hwnd) == 0 || IsWindowVisible(hwnd) == 0 {
            return None;
        }
        if GetAncestor(hwnd, GA_ROOT) != hwnd || protected_window(hwnd) {
            return None;
        }
        let mut process_id = 0;
        let thread_id = GetWindowThreadProcessId(hwnd, &mut process_id);
        if thread_id == 0 || process_id == 0 || process_id == GetCurrentProcessId() {
            return None;
        }
        let style = extended_style(hwnd).ok()?;
        if style & WS_EX_TOOLWINDOW as isize != 0 || cloaked_or_unknown(hwnd) {
            return None;
        }

        // 外进程顶层窗口只读取系统保存的标题，不发送 WM_GETTEXT
        let length = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
        if length <= 0 || blank_title(&title[..length as usize]) {
            return None;
        }
        let identity = WindowIdentity {
            hwnd,
            process_id,
            thread_id,
        };
        identity
            .matches()
            .then_some((identity, &title[..length as usize]))
    }
}

fn blank_title(title: &[u16]) -> bool {
    char::decode_utf16(title.iter().copied()).all(|ch| ch.is_ok_and(char::is_whitespace))
}

#[test]
fn picker_and_search_agree_on_blank_titles() {
    for title in [
        &[][..],
        &[0x20, 9, 0x3000],
        &[0x20, 0x4e2d],
        &[0xd800],
        &[0xd83d, 0xde00],
    ] {
        assert_eq!(
            blank_title(title),
            String::from_utf16_lossy(title).trim().is_empty()
        );
    }
}

pub fn transparency_of(window: &WindowInfo) -> Result<u8, String> {
    validate_target(window)?;
    let current = snapshot(window.hwnd)?;
    if !window.identity().matches() {
        return Err(tr(
            "目标窗口已关闭或发生变化，请刷新列表",
            "The target window has closed or changed; refresh the list",
        )
        .into());
    }
    Ok(snapshot_transparency(current))
}

fn snapshot_transparency(current: Snapshot) -> u8 {
    alpha_transparency(snapshot_alpha(current))
}

pub(super) fn alpha_transparency(alpha: u8) -> u8 {
    (((255 - alpha as u32) * 100 + 127) / 255) as u8
}

fn snapshot_alpha(current: Snapshot) -> u8 {
    current.attributes.map_or(255, LayeredAttributes::opacity)
}

pub(super) fn transparency_alpha(transparency: u8) -> u8 {
    (((100 - transparency as u32) * 255 + 50) / 100) as u8
}

fn snapshot_with_transparency(current: Snapshot, transparency: u8) -> Snapshot {
    let attributes = current.attributes.unwrap_or(LayeredAttributes {
        color_key: 0,
        alpha: 255,
        flags: 0,
    });
    Snapshot {
        layered: true,
        attributes: Some(LayeredAttributes {
            alpha: transparency_alpha(transparency),
            flags: attributes.flags | LWA_ALPHA,
            ..attributes
        }),
    }
}

fn is_visible_restored(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 }
}

fn read_title_change(window: &WindowInfo) -> Option<Rc<str>> {
    if window.process_id == unsafe { GetCurrentProcessId() } {
        return None;
    }
    let mut title = [0u16; 1024];
    unsafe {
        SetLastError(0);
        let length = GetWindowTextW(window.hwnd, title.as_mut_ptr(), title.len() as i32);
        if length == 0 && GetLastError() != 0 {
            return None;
        }
        changed_title(&window.title, &title[..length as usize])
    }
}

pub(crate) fn window_is_topmost(hwnd: HWND) -> Result<bool, String> {
    topmost::is_topmost(hwnd)
}

fn snapshot(hwnd: HWND) -> Result<Snapshot, String> {
    snapshot_for_style(hwnd, extended_style(hwnd)?)
}

fn snapshot_for_style(hwnd: HWND, style: isize) -> Result<Snapshot, String> {
    let layered = style & WS_EX_LAYERED as isize != 0;
    let attributes = layered
        .then(|| LayeredAttributes::capture(hwnd))
        .transpose()?;
    Ok(Snapshot {
        layered,
        attributes,
    })
}

fn extended_style(hwnd: HWND) -> Result<isize, String> {
    unsafe {
        SetLastError(0);
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as isize;
        let error = GetLastError();
        if style == 0 && error != 0 {
            Err(api_error(
                tr("无法读取窗口样式", "Cannot read the window style"),
                error,
            ))
        } else {
            Ok(style)
        }
    }
}

fn set_extended_style(hwnd: HWND, style: isize) -> Result<(), String> {
    unsafe {
        SetLastError(0);
        let previous = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style as _);
        let error = GetLastError();
        if previous == 0 && error != 0 {
            Err(api_error(
                tr(
                    "无法设置窗口分层样式",
                    "Cannot set the layered window style",
                ),
                error,
            ))
        } else {
            Ok(())
        }
    }
}

fn validate_taskbar_candidate(window: &WindowInfo) -> Result<(), String> {
    validate_target(window)?;
    let style = extended_style(window.hwnd)?;
    unsafe {
        if IsWindowVisible(window.hwnd) == 0 || cloaked_or_unknown(window.hwnd) {
            return Err(tr("当前窗口未显示或可见性未知，不能安全隐藏任务栏按钮", "The window is not visible or its visibility is unknown; its taskbar button cannot be safely hidden").into());
        }
        if style & WS_EX_TOOLWINDOW as isize != 0 {
            return Err(tr(
                "工具窗口没有标准任务栏按钮，不能安全隐藏",
                "Tool windows have no standard taskbar button and cannot be safely hidden",
            )
            .into());
        }
        if style & WS_EX_NOACTIVATE as isize != 0 && style & WS_EX_APPWINDOW as isize == 0 {
            return Err(tr("该窗口不具备标准任务栏资格，不能安全隐藏", "The window is not eligible for a standard taskbar button and cannot be safely hidden").into());
        }
        SetLastError(0);
        let owner = GetWindow(window.hwnd, GW_OWNER);
        let error = GetLastError();
        if owner.is_null() && error != 0 {
            return Err(api_error(
                tr(
                    "无法核对窗口任务栏资格",
                    "Cannot verify taskbar eligibility for the window",
                ),
                error,
            ));
        }
        if !owner.is_null() {
            return Err(tr("该窗口具有所属窗口，无法确定原任务栏状态，不能安全隐藏", "The window has an owner; its original taskbar state is unknown and cannot be safely hidden").into());
        }
    }
    if !window.identity().matches() {
        return Err(tr(
            "目标窗口已关闭或发生变化，请刷新列表后重试",
            "The target window has closed or changed; refresh the list and try again",
        )
        .into());
    }
    Ok(())
}

fn validate_target(window: &WindowInfo) -> Result<(), String> {
    if !window.identity().matches() {
        return Err(tr(
            "目标窗口已关闭或发生变化，请刷新列表后重新选择",
            "The target window has closed or changed; refresh the list and select again",
        )
        .into());
    }
    unsafe {
        if window.process_id == GetCurrentProcessId() {
            return Err(tr(
                "不能修改本软件自身的窗口",
                "The application's own window cannot be modified",
            )
            .into());
        }
        if GetAncestor(window.hwnd, GA_ROOT) != window.hwnd || protected_window(window.hwnd) {
            return Err(tr(
                "不能修改桌面、任务栏或系统窗口",
                "Desktop, taskbar, and system windows cannot be modified",
            )
            .into());
        }
    }
    Ok(())
}

unsafe fn protected_window(hwnd: HWND) -> bool {
    if hwnd == GetDesktopWindow() || hwnd == GetShellWindow() {
        return true;
    }
    let mut class = [0u16; 256];
    let length = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
    if length <= 0 {
        return true;
    }
    let class = &class[..length as usize];
    [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "#32769",
        "MultitaskingViewFrame",
    ]
    .into_iter()
    .any(|name| name.len() == class.len() && class.iter().copied().eq(name.encode_utf16()))
}

unsafe fn cloaked_or_unknown(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    let result = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED as u32,
        &mut cloaked as *mut u32 as *mut c_void,
        size_of::<u32>() as u32,
    );
    result < 0 || cloaked != 0
}

fn next_id() -> usize {
    loop {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        if id != 0 {
            return id;
        }
    }
}

fn api_error(action: &str, code: u32) -> String {
    let detail = if code == 0 {
        tr(
            "系统未返回具体错误码",
            "The system did not provide an error code",
        )
        .to_string()
    } else {
        format!(
            "{}{} {code}",
            std::io::Error::from_raw_os_error(code as i32),
            tr("，错误", "; error")
        )
    };
    if code == ERROR_ACCESS_DENIED || code == ERROR_PRIVILEGE_NOT_HELD {
        format!(
            "{action}{}{detail}{}",
            tr("：", ": "),
            tr(
                "。目标可能以更高权限运行，可尝试以管理员身份启动本软件",
                ". The target may run with elevated privileges; try running Trans as administrator"
            )
        )
    } else {
        format!("{action}{}{detail}", tr("：", ": "))
    }
}
