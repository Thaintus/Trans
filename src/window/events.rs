use std::cell::RefCell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

use crate::config::localization::tr;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, IsWindow, PostMessageW, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_SHOW,
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GWL_STYLE,
    OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WS_VISIBLE,
};

const CHECK_INTERVAL_MS: u64 = 16;
const ACTIVITY_SETTLE_MS: u64 = 400;
const MAX_BATCH_DURATION_MS: u64 = 1_000;
const HIDDEN_CHECK_INTERVAL: Duration = Duration::from_millis(350);
const CLOSE_DELAY: Duration = Duration::from_millis(50);
const MAX_CLOSE_DELAY: Duration = Duration::from_millis(1600);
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
    pub hidden_child: bool,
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
    destroyed: bool,
    renamed: bool,
    refresh_list: bool,
}

impl PendingEvents {
    fn record(&mut self, event: u32, watch: Watch) {
        self.renamed |= event == EVENT_OBJECT_NAMECHANGE;
        self.refresh_list |=
            !matches!(event, EVENT_OBJECT_LOCATIONCHANGE | EVENT_OBJECT_NAMECHANGE);
        match event {
            EVENT_OBJECT_HIDE | EVENT_OBJECT_DESTROY | EVENT_SYSTEM_MINIMIZESTART => {
                // 取消标记保留到消费阶段，随后显示也必须先终止旧批次
                self.destroyed |= event == EVENT_OBJECT_DESTROY;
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

struct CloseCheck {
    due: Instant,
    delay: Duration,
}

pub struct WindowEvents {
    hooks: Vec<HWINEVENTHOOK>,
    location_hook: Option<HWINEVENTHOOK>,
    checks: HashMap<usize, PendingCheck>,
    closing: HashMap<(usize, usize), CloseCheck>,
    updates: WindowEventUpdates,
    hidden_children: Vec<(HWND, Watch)>,
    next_show_check: Option<Instant>,
    _registration_thread: PhantomData<*mut ()>,
}

#[derive(Default)]
pub struct WindowEventUpdates {
    pub refresh_list: bool,
    pub renamed: Option<(HWND, usize)>,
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
            closing: HashMap::new(),
            updates: WindowEventUpdates::default(),
            hidden_children: Vec::new(),
            next_show_check: None,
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
        self.hidden_children.clear();
        // 迭代器会调用窗口 API，取到单个结果后再借用收件箱
        for (hwnd, watch) in targets {
            if hwnd.is_null() {
                continue;
            }
            has_container |= watch.container;
            if watch.hidden_child {
                self.hidden_children.push((hwnd, watch));
            }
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
            self.closing.retain(|(hwnd, token), _| {
                targets
                    .get(hwnd)
                    .is_some_and(|target| target.watch.token == *token)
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
                self.updates = WindowEventUpdates::default();
                targets.shrink_to_fit();
                self.checks.shrink_to_fit();
                self.closing.shrink_to_fit();
                events.pending.shrink_to_fit();
            }
        });
        if self.hidden_children.is_empty() {
            self.next_show_check = None;
        } else {
            self.next_show_check
                .get_or_insert_with(|| Instant::now() + HIDDEN_CHECK_INTERVAL);
        }
        if !has_container {
            self.hidden_children.shrink_to_fit();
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

    // 父窗不可见时，子窗恢复 WS_VISIBLE 可能没有 SHOW 事件，只在隐藏期间读取这一位
    fn check_hidden_children(&mut self, now: Instant, visible: impl Fn(HWND) -> bool) {
        if !self.next_show_check.is_some_and(|due| due <= now) {
            return;
        }
        self.next_show_check = Some(now + HIDDEN_CHECK_INTERVAL);
        for &(hwnd, watch) in &self.hidden_children {
            let key = (hwnd as usize, watch.token);
            if !self.closing.contains_key(&key) && visible(hwnd) {
                EVENTS.with_borrow_mut(|events| {
                    events
                        .pending
                        .entry(key)
                        .or_default()
                        .record(EVENT_OBJECT_SHOW, watch);
                });
            }
        }
    }

    pub fn take_ready(&mut self, defer_moves: bool) -> &WindowEventUpdates {
        let now = Instant::now();
        self.check_hidden_children(now, |hwnd| unsafe {
            GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE != 0
        });
        // 消费方借用本轮结果，拖动和透明度补检复用两个队列的容量
        let updates = &mut self.updates;
        updates.refresh_list = false;
        updates.renamed = None;
        updates.deferred_containers = false;
        updates.ready.clear();
        updates.taskbar.clear();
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
                // 销毁通知可能早于句柄失效，期间不再向正在关闭的目标同步布局或透明度
                if pending.destroyed {
                    self.closing.entry((hwnd, token)).or_insert(CloseCheck {
                        due: now + CLOSE_DELAY,
                        delay: CLOSE_DELAY,
                    });
                }
                if self.closing.contains_key(&(hwnd, token)) {
                    continue;
                }
                updates.refresh_list |= pending.refresh_list;
                // 同一窗口连续改名只更新一行，混合批次或拖动选窗时统一刷新
                if pending.renamed
                    && (defer_moves
                        || target.hidden_child
                        || updates.renamed.replace((hwnd as HWND, token)).is_some())
                {
                    updates.refresh_list = true;
                }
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
        self.collect_closed(now, |hwnd| unsafe { IsWindow(hwnd) != 0 });
        &self.updates
    }

    fn collect_closed(&mut self, now: Instant, exists: impl Fn(HWND) -> bool) {
        let updates = &mut self.updates;
        self.closing.retain(|&(hwnd, token), check| {
            if check.due > now {
                return true;
            }
            if exists(hwnd as HWND) {
                // 仅对已收到销毁事件的窗口退避复核，原句柄仍有效时不做破坏性操作
                if check.delay < MAX_CLOSE_DELAY {
                    check.delay *= 2;
                    check.due = now + check.delay;
                    return true;
                }
            } else {
                updates.ready.push((hwnd as HWND, token));
            }
            updates.refresh_list = true;
            false
        });
    }

    pub fn next_delay_ms(&self) -> Option<u32> {
        let now = Instant::now();
        self.checks
            .values()
            .map(PendingCheck::deadline)
            .chain(self.closing.values().map(|check| check.due))
            .chain(self.next_show_check)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor() -> WindowEvents {
        WindowEvents {
            hooks: Vec::new(),
            location_hook: None,
            checks: HashMap::new(),
            closing: HashMap::new(),
            updates: WindowEventUpdates::default(),
            hidden_children: Vec::new(),
            next_show_check: None,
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
    fn title_updates_coalesce_without_hiding_layout_or_lifecycle_events() {
        let mut monitor = monitor();
        let host = 18 as HWND;
        let other = 19 as HWND;
        monitor.set_targets([
            (
                host,
                Watch {
                    token: 1,
                    container: true,
                    ..Watch::default()
                },
            ),
            (
                other,
                Watch {
                    token: 2,
                    ..Watch::default()
                },
            ),
        ]);
        record(host, 1, EVENT_OBJECT_NAMECHANGE);
        record(host, 1, EVENT_OBJECT_NAMECHANGE);
        record(host, 1, EVENT_OBJECT_LOCATIONCHANGE);
        let single = monitor.take_ready(false);
        assert_eq!(single.renamed, Some((host, 1)));
        assert_eq!(single.ready, [(host, 1)]);
        assert!(!single.refresh_list);
        record(host, 1, EVENT_OBJECT_NAMECHANGE);
        record(other, 2, EVENT_OBJECT_NAMECHANGE);
        assert!(monitor.take_ready(false).refresh_list);
        record(other, 2, EVENT_OBJECT_NAMECHANGE);
        record(other, 2, EVENT_OBJECT_HIDE);
        assert!(monitor.take_ready(false).refresh_list);
        record(other, 2, EVENT_OBJECT_NAMECHANGE);
        assert!(monitor.take_ready(true).refresh_list);
    }

    #[test]
    fn hidden_child_checks_only_run_until_the_child_reopens() {
        let hwnd = 16 as HWND;
        let mut monitor = monitor();
        let hidden = Watch {
            token: 6,
            container: true,
            hidden_child: true,
            taskbar: true,
            ..Watch::default()
        };
        monitor.set_targets([(hwnd, hidden)]);
        let due = monitor.next_show_check.unwrap();
        monitor.check_hidden_children(due, |_| false);
        let unchanged = monitor.take_ready(false);
        assert!(!unchanged.refresh_list && unchanged.ready.is_empty());
        monitor.set_targets([(hwnd, hidden)]);
        assert_eq!(monitor.next_show_check, Some(due + HIDDEN_CHECK_INTERVAL));
        monitor.check_hidden_children(due + HIDDEN_CHECK_INTERVAL, |_| true);
        record(hwnd, 6, EVENT_OBJECT_LOCATIONCHANGE);
        let shown = monitor.take_ready(false);
        assert!(shown.refresh_list);
        assert_eq!(shown.ready, [(hwnd, 6)]);
        assert_eq!(shown.taskbar, [(hwnd, 6)]);
        monitor.set_targets([(
            hwnd,
            Watch {
                hidden_child: false,
                ..hidden
            },
        )]);
        assert!(monitor.next_delay_ms().is_none());
        monitor.check_hidden_children(due + HIDDEN_CHECK_INTERVAL * 2, |_| {
            panic!("visible window polled")
        });
        assert!(monitor.take_ready(false).ready.is_empty());
    }

    #[test]
    fn destruction_waits_for_invalid_handle_and_keeps_the_original_token() {
        let hwnd = 19 as HWND;
        let watch = Watch {
            token: 7,
            container: true,
            taskbar: true,
            ..Watch::default()
        };
        let mut monitor = monitor();
        monitor.set_targets([(hwnd, watch)]);
        record(hwnd, 7, EVENT_OBJECT_HIDE);
        record(hwnd, 7, EVENT_OBJECT_DESTROY);
        record(hwnd, 7, EVENT_OBJECT_LOCATIONCHANGE);
        monitor.take_ready(false);
        assert!(
            monitor.updates.ready.is_empty()
                && monitor.updates.taskbar.is_empty()
                && !monitor.updates.refresh_list
        );
        assert!(monitor.next_delay_ms().is_some());
        monitor.set_targets([(hwnd, watch)]);
        let key = (hwnd as usize, 7);
        let first = monitor.closing[&key].due;
        monitor.collect_closed(first, |_| true);
        assert!(monitor.updates.ready.is_empty() && !monitor.updates.refresh_list);
        assert_eq!(monitor.closing[&key].due, first + CLOSE_DELAY * 2);
        monitor.collect_closed(first + CLOSE_DELAY * 2, |_| false);
        assert_eq!(monitor.updates.ready, [(hwnd, 7)]);
        assert!(monitor.updates.refresh_list && monitor.next_delay_ms().is_none());

        record(hwnd, 7, EVENT_OBJECT_DESTROY);
        monitor.take_ready(true);
        monitor.set_targets([(hwnd, Watch { token: 8, ..watch })]);
        assert!(monitor.next_delay_ms().is_none());
        assert!(monitor.take_ready(false).ready.is_empty());
    }

    #[test]
    fn destruction_rechecks_are_bounded_and_do_not_write_to_a_live_handle() {
        let hwnd = 20 as HWND;
        let mut monitor = monitor();
        monitor.set_targets([(
            hwnd,
            Watch {
                token: 9,
                transparency: true,
                ..Watch::default()
            },
        )]);
        record(hwnd, 9, EVENT_OBJECT_SHOW);
        monitor.take_ready(false);
        record(hwnd, 9, EVENT_OBJECT_DESTROY);
        monitor.take_ready(false);
        assert!(monitor.checks.is_empty());
        for _ in 0..6 {
            let due = monitor.closing[&(hwnd as usize, 9)].due;
            monitor.collect_closed(due, |_| true);
        }
        assert!(monitor.updates.refresh_list && monitor.updates.ready.is_empty());
        assert!(monitor.next_delay_ms().is_none());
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
