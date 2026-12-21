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

#[derive(Clone, Copy)]
struct Target {
    token: usize,
    maintain: bool,
    container: bool,
    live: bool,
}

#[derive(Default)]
struct PendingEvents {
    request_maintenance: bool,
    request_taskbar: bool,
    cancel_prior_checks: bool,
    full_sync: bool,
}

impl PendingEvents {
    fn record(&mut self, event: u32, maintain: bool) {
        self.full_sync |= event != EVENT_OBJECT_LOCATIONCHANGE || !maintain;
        match event {
            EVENT_OBJECT_HIDE | EVENT_OBJECT_DESTROY | EVENT_SYSTEM_MINIMIZESTART => {
                // 取消标记保留到消费阶段，随后显示也必须先终止旧批次
                self.cancel_prior_checks = true;
                self.request_maintenance = false;
                self.request_taskbar = false;
            }
            EVENT_SYSTEM_FOREGROUND | EVENT_OBJECT_SHOW | EVENT_SYSTEM_MINIMIZEEND if maintain => {
                self.request_maintenance = true;
                self.request_taskbar |=
                    matches!(event, EVENT_OBJECT_SHOW | EVENT_SYSTEM_MINIMIZEEND);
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
    next_check: Instant,
    ends_at: Instant,
    request_taskbar: bool,
}

impl PendingCheck {
    fn deadline(&self) -> Instant {
        self.next_check.min(self.ends_at)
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
    pub sync_containers: bool,
    pub ready: Vec<(HWND, usize)>,
    pub taskbar: Vec<(HWND, usize)>,
}

impl WindowEventUpdates {
    fn finish_batch(&mut self, hwnd: usize, check: &PendingCheck) {
        self.refresh_list = true;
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

    pub fn set_targets(&mut self, targets: impl IntoIterator<Item = (HWND, usize, bool, bool)>) {
        let mut has_container = false;
        // 迭代器会调用窗口 API，取到单个结果后再借用收件箱
        for (hwnd, token, maintain, container) in targets {
            if hwnd.is_null() {
                continue;
            }
            has_container |= container;
            EVENTS.with_borrow_mut(|events| {
                events.targets.insert(
                    hwnd as usize,
                    Target {
                        token,
                        maintain,
                        container,
                        live: true,
                    },
                );
            });
        }
        EVENTS.with_borrow_mut(|events| {
            let targets = &mut events.targets;
            targets.retain(|_, target| std::mem::take(&mut target.live));
            self.checks.retain(|hwnd, check| {
                targets.get(hwnd).is_some_and(|target| {
                    target.token == check.token && target.maintain && !target.container
                })
            });
            events.pending.retain(|(hwnd, token), pending| {
                let Some(target) = targets.get(hwnd) else {
                    return false;
                };
                if target.token != *token {
                    return false;
                }
                if !target.maintain {
                    pending.request_maintenance = false;
                    pending.request_taskbar = false;
                }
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
            updates.refresh_list = !events.pending.is_empty();
            updates.sync_containers = updates.refresh_list
                && (defer_moves || events.pending.values().any(|event| event.full_sync));
            // 仅处理内存中的事件，复用队列容量，释放借用后再调用窗口 API
            for ((hwnd, token), pending) in events.pending.drain() {
                let target = events
                    .targets
                    .get(&hwnd)
                    .filter(|target| target.token == token);
                let Some(target) = target else {
                    self.checks.remove(&hwnd);
                    continue;
                };
                if pending.cancel_prior_checks {
                    self.checks.remove(&hwnd);
                }
                if !target.maintain {
                    continue;
                }
                if target.container {
                    // 仅位置变化时只同步发生移动的宿主，选窗期间仍合并到结束时处理
                    self.checks.remove(&hwnd);
                    if !updates.sync_containers || pending.request_maintenance {
                        updates.ready.push((hwnd as HWND, token));
                    }
                    if pending.request_taskbar {
                        updates.taskbar.push((hwnd as HWND, token));
                    }
                    continue;
                }
                if !pending.request_maintenance {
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
                // 每个新活动立即检查，后续短时补检可延长但整批不超过一秒
                self.checks
                    .entry(hwnd)
                    .and_modify(|check| {
                        check.next_check = now;
                        check.ends_at = (now + Duration::from_millis(ACTIVITY_SETTLE_MS)).min(
                            check.batch_started + Duration::from_millis(MAX_BATCH_DURATION_MS),
                        );
                        check.request_taskbar |= pending.request_taskbar;
                    })
                    .or_insert(PendingCheck {
                        token,
                        batch_started: now,
                        next_check: now,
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
            updates.ready.push((*hwnd as HWND, check.token));
            if check.ends_at <= now {
                updates.finish_batch(*hwnd, check);
                return false;
            }
            // 从本次消费时间安排下一次检查，消息阻塞后不补跑漏掉的检查
            check.next_check = now + Duration::from_millis(CHECK_INTERVAL_MS);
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

#[test]
fn replacing_window_token_discards_old_events_and_scheduled_checks() {
    let hwnd = 17 as HWND;
    let mut monitor = WindowEvents {
        hooks: Vec::new(),
        location_hook: None,
        checks: HashMap::new(),
        _registration_thread: PhantomData,
    };
    let record = |token, event| {
        EVENTS.with(|events| {
            events
                .borrow_mut()
                .pending
                .entry((hwnd as usize, token))
                .or_default()
                .record(event, true);
        });
    };
    monitor.set_targets([(hwnd, 1, true, false)]);
    record(1, EVENT_OBJECT_SHOW);
    assert_eq!(monitor.take_ready(false).ready, [(hwnd, 1)]);
    assert!(monitor.next_delay_ms().is_some());
    monitor.checks.get_mut(&(hwnd as usize)).unwrap().ends_at = Instant::now();
    record(1, EVENT_OBJECT_SHOW);
    let renewed = monitor.take_ready(false);
    assert_eq!(renewed.ready, [(hwnd, 1)]);
    assert_eq!(renewed.taskbar, [(hwnd, 1)]);
    assert!(monitor.next_delay_ms().is_some());
    record(1, EVENT_OBJECT_SHOW);
    monitor.set_targets([(hwnd, 2, true, true)]);
    assert!(monitor.next_delay_ms().is_none());
    let stale = monitor.take_ready(false);
    assert!(!stale.sync_containers);
    assert!(stale.ready.is_empty() && stale.taskbar.is_empty());
    record(2, EVENT_OBJECT_SHOW);
    let current = monitor.take_ready(false);
    assert_eq!(current.ready, [(hwnd, 2)]);
    assert_eq!(current.taskbar, [(hwnd, 2)]);
    assert!(monitor.next_delay_ms().is_none());
    assert!(!monitor.take_ready(false).sync_containers);
    record(2, EVENT_OBJECT_LOCATIONCHANGE);
    let moved = monitor.take_ready(false);
    assert!(moved.refresh_list && !moved.sync_containers);
    assert_eq!(moved.ready, [(hwnd, 2)]);
    assert!(moved.taskbar.is_empty() && monitor.next_delay_ms().is_none());
    record(2, EVENT_OBJECT_LOCATIONCHANGE);
    let deferred = monitor.take_ready(true);
    assert!(deferred.sync_containers && deferred.ready.is_empty());
    record(2, EVENT_OBJECT_LOCATIONCHANGE);
    record(2, EVENT_OBJECT_HIDE);
    let hidden = monitor.take_ready(false);
    assert!(hidden.sync_containers && hidden.ready.is_empty());
    assert!(EVENTS.with_borrow(|events| events.pending.capacity() > 0));
    monitor.set_targets([]);
    assert_eq!(EVENTS.with_borrow(|events| events.pending.capacity()), 0);
    assert_eq!(monitor.checks.capacity(), 0);
    assert_eq!(EVENTS.with_borrow(|events| events.targets.capacity()), 0);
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
        let target = *events.targets.get(&(hwnd as usize))?;
        // 只有容器需要跟随目标的尺寸和最大化变化，普通窗口移动不触发同步
        if event == EVENT_OBJECT_LOCATIONCHANGE && !target.container {
            return None;
        }
        events
            .pending
            .entry((hwnd as usize, target.token))
            .or_default()
            .record(event, target.maintain);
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
