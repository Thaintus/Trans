use std::cell::RefCell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

use crate::localization::tr;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    PostMessageW, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE,
    EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};

const CHECK_INTERVAL_MS: u64 = 16;
const ACTIVITY_SETTLE_MS: u64 = 400;
const MAX_BATCH_DURATION_MS: u64 = 1_000;
const MONITORED_EVENTS: [u32; 7] = [
    EVENT_SYSTEM_FOREGROUND,
    EVENT_OBJECT_SHOW,
    EVENT_SYSTEM_MINIMIZEEND,
    EVENT_OBJECT_NAMECHANGE,
    EVENT_OBJECT_DESTROY,
    EVENT_OBJECT_HIDE,
    EVENT_SYSTEM_MINIMIZESTART,
];

#[derive(Clone, Copy, Default)]
pub(crate) struct Watch {
    pub token: usize,
    pub container: bool,
    pub transparency: bool,
    pub taskbar: bool,
}

struct Target {
    watch: Watch,
    live: bool,
}

#[derive(Default)]
struct PendingEvents {
    request_maintenance: bool,
    request_taskbar: bool,
    cancel_prior_checks: bool,
    refresh_list: bool,
}

impl PendingEvents {
    fn record(&mut self, event: u32, watch: Watch) {
        self.refresh_list |= event != EVENT_OBJECT_LOCATIONCHANGE;
        match event {
            EVENT_OBJECT_HIDE | EVENT_OBJECT_DESTROY | EVENT_SYSTEM_MINIMIZESTART => {
                // 取消标记保留到消费阶段，随后显示也必须先终止旧批次
                self.cancel_prior_checks = true;
                self.request_maintenance = false;
                self.request_taskbar = false;
            }
            EVENT_SYSTEM_FOREGROUND | EVENT_OBJECT_SHOW | EVENT_SYSTEM_MINIMIZEEND => {
                self.request_maintenance |= watch.container || watch.transparency;
                self.request_taskbar |= watch.taskbar && event != EVENT_SYSTEM_FOREGROUND;
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct EventInbox {
    sink: usize,
    message: u32,
    targets: HashMap<usize, Target>,
    pending: HashMap<(usize, usize), PendingEvents>,
    notification_posted: bool,
}

thread_local! {
    static EVENTS: RefCell<EventInbox> = RefCell::new(EventInbox::default());
}

struct PendingCheck {
    token: usize,
    batch_started: Instant,
    next_check: Option<Instant>,
    ends_at: Instant,
    request_taskbar: bool,
}

impl PendingCheck {
    fn deadline(&self) -> Instant {
        self.next_check
            .map_or(self.ends_at, |next| next.min(self.ends_at))
    }
}

pub struct WindowEvents {
    hooks: Vec<HWINEVENTHOOK>,
    location_hook: Option<HWINEVENTHOOK>,
    checks: HashMap<usize, PendingCheck>,
    _registration_thread: PhantomData<*mut ()>,
}

#[derive(Default)]
pub struct WindowEventUpdates {
    pub refresh_list: bool,
    pub deferred_containers: bool,
    pub ready: Vec<(HWND, usize)>,
    pub taskbar: Vec<(HWND, usize)>,
}

impl WindowEventUpdates {
    fn finish_batch(&mut self, hwnd: usize, check: &PendingCheck) {
        // 重申任务栏隐藏不会改变列表内容，失效登记由调用方单独检查
        self.refresh_list |= check.next_check.is_some();
        if check.request_taskbar {
            self.taskbar.push((hwnd as HWND, check.token));
        }
    }
}

fn install_hook(event: u32) -> Result<HWINEVENTHOOK, String> {
    let hook = unsafe {
        SetWinEventHook(
            event,
            event,
            null_mut(),
            Some(window_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };
    if hook.is_null() {
        return Err(tr(
            "无法注册窗口事件监听",
            "Could not register window event monitoring",
        )
        .into());
    }
    Ok(hook)
}

impl WindowEvents {
    pub unsafe fn new(sink: HWND, notification_message: u32) -> Result<Self, String> {
        if sink.is_null() {
            return Err(tr(
                "窗口事件监听需要有效的消息窗口",
                "Window event monitoring requires a valid message window",
            )
            .into());
        }
        let initialized = EVENTS.with(|events| {
            let Ok(mut events) = events.try_borrow_mut() else {
                return false;
            };
            if events.sink != 0 {
                return false;
            }
            *events = EventInbox {
                sink: sink as usize,
                message: notification_message,
                ..EventInbox::default()
            };
            true
        });
        if !initialized {
            return Err(tr(
                "当前线程已有窗口事件监听",
                "The current thread already has a window event monitor",
            )
            .into());
        }

        let mut monitor = Self {
            hooks: Vec::with_capacity(MONITORED_EVENTS.len()),
            location_hook: None,
            checks: HashMap::new(),
            _registration_thread: PhantomData,
        };
        for event in MONITORED_EVENTS {
            monitor.hooks.push(install_hook(event)?);
        }
        Ok(monitor)
    }

    // 只有容器需要跟随目标尺寸变化，在修改窗口前确保监听已就绪
    pub fn watch_container_locations(&mut self) -> Result<(), String> {
        if self.location_hook.is_none() {
            self.location_hook = Some(install_hook(EVENT_OBJECT_LOCATIONCHANGE)?);
        }
        Ok(())
    }

    pub fn set_targets(&mut self, targets: impl IntoIterator<Item = (HWND, Watch)>) {
        let mut has_container = false;
        // 迭代器会调用窗口 API，取到单个结果后再借用收件箱
        for (hwnd, watch) in targets {
            if hwnd.is_null() {
                continue;
            }
            has_container |= watch.container;
            EVENTS.with_borrow_mut(|events| {
                events
                    .targets
                    .insert(hwnd as usize, Target { watch, live: true });
            });
        }
        EVENTS.with_borrow_mut(|events| {
            let targets = &mut events.targets;
            targets.retain(|_, target| std::mem::take(&mut target.live));
            self.checks.retain(|hwnd, check| {
                let Some(target) = targets.get(hwnd) else {
                    return false;
                };
                let watch = target.watch;
                if !watch.transparency {
                    check.next_check = None;
                }
                check.request_taskbar &= watch.taskbar;
                watch.token == check.token
                    && !watch.container
                    && (check.next_check.is_some() || check.request_taskbar)
            });
            events.pending.retain(|(hwnd, token), pending| {
                let Some(target) = targets.get(hwnd) else {
                    return false;
                };
                if target.watch.token != *token {
                    return false;
                }
                pending.request_maintenance &= target.watch.container || target.watch.transparency;
                pending.request_taskbar &= target.watch.taskbar;
                true
            });
            if targets.is_empty() {
                targets.shrink_to_fit();
                self.checks.shrink_to_fit();
                events.pending.shrink_to_fit();
            }
        });
        if !has_container {
            self.stop_watching_locations();
        }
    }

    fn stop_watching_locations(&mut self) {
        if let Some(hook) = self.location_hook {
            if unsafe { UnhookWinEvent(hook) } != 0 {
                self.location_hook = None;
            }
        }
    }

    pub fn notification_failed(sink: HWND, message: u32) {
        EVENTS.with(|events| {
            if let Ok(mut events) = events.try_borrow_mut() {
                if events.sink == sink as usize && events.message == message {
                    events.notification_posted = false;
                }
            }
        });
    }

    pub fn take_ready(&mut self, defer_moves: bool) -> WindowEventUpdates {
        let now = Instant::now();
        let mut updates = WindowEventUpdates::default();
        EVENTS.with_borrow_mut(|events| {
            events.notification_posted = false;
            // 仅处理内存中的事件，复用队列容量，释放借用后再调用窗口 API
            for ((hwnd, token), pending) in events.pending.drain() {
                let target = events
                    .targets
                    .get(&hwnd)
                    .map(|target| target.watch)
                    .filter(|target| target.token == token);
                let Some(target) = target else {
                    self.checks.remove(&hwnd);
                    continue;
                };
                if pending.cancel_prior_checks || target.container {
                    self.checks.remove(&hwnd);
                }
                updates.refresh_list |= pending.refresh_list;
                if target.container {
                    // 每个目标只同步一次，重新显示宿主后再处理任务栏
                    if defer_moves {
                        updates.deferred_containers = true;
                        updates.refresh_list = true;
                    }
                    if !defer_moves || pending.request_maintenance {
                        updates.ready.push((hwnd as HWND, token));
                    }
                    if pending.request_taskbar {
                        updates.taskbar.push((hwnd as HWND, token));
                    }
                    continue;
                }
                if !pending.request_maintenance && !pending.request_taskbar {
                    continue;
                }
                // 结算旧批次的任务栏维护，透明度由新批次的即时检查一并处理
                if self
                    .checks
                    .get(&hwnd)
                    .is_some_and(|check| check.token != token || check.ends_at <= now)
                {
                    if let Some(check) = self.checks.remove(&hwnd) {
                        if check.token == token {
                            updates.finish_batch(hwnd, &check);
                        }
                    }
                }
                // 只有透明度需要连续补检，单独隐藏任务栏时直接等到批次结束
                let next_check = target.transparency.then_some(now);
                self.checks
                    .entry(hwnd)
                    .and_modify(|check| {
                        check.next_check = next_check;
                        check.ends_at = (now + Duration::from_millis(ACTIVITY_SETTLE_MS)).min(
                            check.batch_started + Duration::from_millis(MAX_BATCH_DURATION_MS),
                        );
                        check.request_taskbar |= pending.request_taskbar;
                    })
                    .or_insert(PendingCheck {
                        token,
                        batch_started: now,
                        next_check,
                        ends_at: now + Duration::from_millis(ACTIVITY_SETTLE_MS),
                        request_taskbar: pending.request_taskbar,
                    });
            }
        });

        self.checks.retain(|hwnd, check| {
            // 每个句柄只有一个批次，容器已从 checks 移除，无需线性扫描去重
            if check.deadline() > now {
                return true;
            }
            if check.next_check.is_some() {
                updates.ready.push((*hwnd as HWND, check.token));
            }
            if check.ends_at <= now {
                updates.finish_batch(*hwnd, check);
                return false;
            }
            // 从本次消费时间安排下一次检查，消息阻塞后不补跑漏掉的检查
            check.next_check = Some(now + Duration::from_millis(CHECK_INTERVAL_MS));
            true
        });
        updates
    }

    pub fn next_delay_ms(&self) -> Option<u32> {
        let now = Instant::now();
        self.checks
            .values()
            .map(PendingCheck::deadline)
            .min()
            .map(|deadline| {
                let duration = deadline.saturating_duration_since(now);
                // 向上取整，避免毫秒截断使定时器提前触发
                let milliseconds =
                    duration.as_millis() + u128::from(duration.subsec_nanos() % 1_000_000 != 0);
                milliseconds.clamp(1, u128::from(u32::MAX)) as u32
            })
    }
}

impl Drop for WindowEvents {
    fn drop(&mut self) {
        // 先停止回调投递，再在注册线程释放 hooks
        EVENTS.with(|events| *events.borrow_mut() = EventInbox::default());
        self.stop_watching_locations();
        for hook in self.hooks.drain(..) {
            unsafe {
                UnhookWinEvent(hook);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor() -> WindowEvents {
        WindowEvents {
            hooks: Vec::new(),
            location_hook: None,
            checks: HashMap::new(),
            _registration_thread: PhantomData,
        }
    }

    fn record(hwnd: HWND, token: usize, event: u32) {
        EVENTS.with_borrow_mut(|events| {
            let watch = events.targets[&(hwnd as usize)].watch;
            assert_eq!(watch.token, token);
            events
                .pending
                .entry((hwnd as usize, token))
                .or_default()
                .record(event, watch);
        });
    }

    #[test]
    fn replacing_window_token_discards_old_events_and_scheduled_checks() {
        let hwnd = 17 as HWND;
        let mut monitor = monitor();
        let tracked = Watch {
            token: 1,
            transparency: true,
            taskbar: true,
            ..Watch::default()
        };
        monitor.set_targets([(hwnd, tracked)]);
        record(hwnd, 1, EVENT_OBJECT_SHOW);
        assert_eq!(monitor.take_ready(false).ready, [(hwnd, 1)]);
        assert!(monitor.next_delay_ms().is_some());
        monitor.checks.get_mut(&(hwnd as usize)).unwrap().ends_at = Instant::now();
        record(hwnd, 1, EVENT_OBJECT_SHOW);
        let renewed = monitor.take_ready(false);
        assert_eq!(renewed.ready, [(hwnd, 1)]);
        assert_eq!(renewed.taskbar, [(hwnd, 1)]);
        assert!(monitor.next_delay_ms().is_some());
        record(hwnd, 1, EVENT_OBJECT_SHOW);
        monitor.set_targets([(
            hwnd,
            Watch {
                token: 2,
                container: true,
                taskbar: true,
                ..Watch::default()
            },
        )]);
        assert!(monitor.next_delay_ms().is_none());
        let stale = monitor.take_ready(false);
        assert!(!stale.refresh_list && !stale.deferred_containers);
        assert!(stale.ready.is_empty() && stale.taskbar.is_empty());
        record(hwnd, 2, EVENT_OBJECT_SHOW);
        record(hwnd, 2, EVENT_OBJECT_LOCATIONCHANGE);
        let current = monitor.take_ready(false);
        assert!(current.refresh_list && !current.deferred_containers);
        assert_eq!(current.ready, [(hwnd, 2)]);
        assert_eq!(current.taskbar, [(hwnd, 2)]);
        assert!(monitor.next_delay_ms().is_none());
        assert!(!monitor.take_ready(false).refresh_list);
        record(hwnd, 2, EVENT_OBJECT_LOCATIONCHANGE);
        let moved = monitor.take_ready(false);
        assert!(!moved.refresh_list && !moved.deferred_containers);
        assert_eq!(moved.ready, [(hwnd, 2)]);
        assert!(moved.taskbar.is_empty() && monitor.next_delay_ms().is_none());
        record(hwnd, 2, EVENT_OBJECT_LOCATIONCHANGE);
        let deferred = monitor.take_ready(true);
        assert!(deferred.refresh_list && deferred.deferred_containers && deferred.ready.is_empty());
        record(hwnd, 2, EVENT_OBJECT_LOCATIONCHANGE);
        record(hwnd, 2, EVENT_OBJECT_HIDE);
        let hidden = monitor.take_ready(false);
        assert!(hidden.refresh_list && !hidden.deferred_containers);
        assert_eq!(hidden.ready, [(hwnd, 2)]);
        assert!(hidden.taskbar.is_empty());
    }

    #[test]
    fn taskbar_only_waits_for_settling_and_cancels_on_hide_or_disable() {
        let hwnd = 18 as HWND;
        let mut monitor = monitor();
        let taskbar = Watch {
            token: 3,
            taskbar: true,
            ..Watch::default()
        };
        monitor.set_targets([(hwnd, taskbar)]);
        record(hwnd, 3, EVENT_SYSTEM_FOREGROUND);
        assert!(monitor.take_ready(false).ready.is_empty());
        assert!(monitor.next_delay_ms().is_none());
        record(hwnd, 3, EVENT_OBJECT_SHOW);
        let shown = monitor.take_ready(false);
        assert!(shown.ready.is_empty() && shown.taskbar.is_empty());
        let batch = monitor.checks.get_mut(&(hwnd as usize)).unwrap();
        assert_eq!(batch.next_check, None);
        assert_eq!(batch.deadline(), batch.ends_at);
        batch.ends_at = Instant::now();
        let settled = monitor.take_ready(false);
        assert!(settled.ready.is_empty() && !settled.refresh_list);
        assert_eq!(settled.taskbar, [(hwnd, 3)]);
        assert!(monitor.next_delay_ms().is_none());
        record(hwnd, 3, EVENT_SYSTEM_MINIMIZEEND);
        monitor.take_ready(false);
        record(hwnd, 3, EVENT_OBJECT_HIDE);
        assert!(monitor.take_ready(false).taskbar.is_empty());
        assert!(monitor.next_delay_ms().is_none());
        monitor.set_targets([(
            hwnd,
            Watch {
                transparency: true,
                ..taskbar
            },
        )]);
        record(hwnd, 3, EVENT_OBJECT_SHOW);
        assert_eq!(monitor.take_ready(false).ready, [(hwnd, 3)]);
        monitor.set_targets([(hwnd, taskbar)]);
        assert!(monitor.checks[&(hwnd as usize)].next_check.is_none());
        monitor.set_targets([(
            hwnd,
            Watch {
                taskbar: false,
                ..taskbar
            },
        )]);
        assert!(monitor.next_delay_ms().is_none());
        assert!(EVENTS.with_borrow(|events| events.pending.capacity() > 0));
        monitor.set_targets([]);
        assert_eq!(EVENTS.with_borrow(|events| events.pending.capacity()), 0);
        assert_eq!(monitor.checks.capacity(), 0);
        assert_eq!(EVENTS.with_borrow(|events| events.targets.capacity()), 0);
    }
}

unsafe extern "system" fn window_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if hwnd.is_null() || object != OBJID_WINDOW || child != 0 {
        return;
    }
    let notification = EVENTS.with(|events| {
        let Ok(mut events) = events.try_borrow_mut() else {
            return None;
        };
        if events.sink == 0 {
            return None;
        }
        let target = events.targets.get(&(hwnd as usize))?.watch;
        // 只有容器需要跟随目标的尺寸和最大化变化，普通窗口移动不触发同步
        if event == EVENT_OBJECT_LOCATIONCHANGE && !target.container {
            return None;
        }
        events
            .pending
            .entry((hwnd as usize, target.token))
            .or_default()
            .record(event, target);
        if events.notification_posted {
            return None;
        }
        events.notification_posted = true;
        Some((events.sink, events.message))
    });
    if let Some((sink, message)) = notification {
        // 释放 TLS 借用后再调用 Win32，防止可重入回调借用冲突
        if PostMessageW(sink as HWND, message, 0, 0) == 0 {
            WindowEvents::notification_failed(sink as HWND, message);
        }
    }
}
