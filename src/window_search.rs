use std::borrow::Cow;
use std::collections::HashSet;
use std::rc::Rc;

use crate::localization::tr;
use crate::window_control::{ChangedWindowInfo, WindowInfo};

// 原标题和 PID 参与搜索，每个空白分词都必须匹配其中一项
pub fn filter_windows<'a>(
    windows: &'a [WindowInfo],
    tracked: &[ChangedWindowInfo],
    query: &str,
    self_process_id: u32,
) -> impl Iterator<Item = &'a WindowInfo> + 'a {
    let tracked: HashSet<_> = tracked.iter().map(|row| row.window.identity()).collect();
    let terms: Vec<_> = query
        .split_whitespace()
        .map(|term| {
            (
                term.to_lowercase(),
                term.bytes().all(|b| b.is_ascii_digit()),
            )
        })
        .collect();
    windows
        .iter()
        .filter(move |window| window.process_id != self_process_id)
        .filter(move |window| !tracked.contains(&window.identity()))
        .filter(move |window| {
            if terms.is_empty() {
                return true;
            }
            // ASCII 标题按字节忽略大小写，其他标题保留完整的 Unicode 小写转换
            let title = if window.title.is_ascii() {
                Cow::Borrowed(window.title.as_ref())
            } else {
                Cow::Owned(window.title.to_lowercase())
            };
            let mut pid = None;
            terms.iter().all(|(term, numeric)| {
                fuzzy_match(&title, term)
                    || (*numeric
                        && fuzzy_match(
                            pid.get_or_insert_with(|| window.process_id.to_string()),
                            term,
                        ))
            })
        })
}

pub fn display_title(window: &WindowInfo) -> Rc<str> {
    if window.title.trim().is_empty() {
        tr("无标题窗口", "Untitled window").into()
    } else if window.title.contains(['\r', '\n', '\t']) {
        window.title.replace(['\r', '\n', '\t'], " ").into()
    } else {
        Rc::clone(&window.title)
    }
}

fn fuzzy_match(text: &str, query: &str) -> bool {
    if query.is_ascii() {
        let mut remaining = text.bytes();
        return query.bytes().all(|wanted| {
            remaining
                .by_ref()
                .any(|actual| actual.eq_ignore_ascii_case(&wanted))
        });
    }
    let mut remaining = text.chars();
    query
        .chars()
        .all(|wanted| remaining.by_ref().any(|actual| actual == wanted))
}

#[test]
fn fuzzy_search_preserves_character_order_and_multiplicity() {
    let title = "应用 A😀A";
    assert!(fuzzy_match("Window 123", "wD13"));
    assert!(!fuzzy_match("Window 123", "dw31"));
    for term in ["", "应用", "应😀", "AA", "A😀A"] {
        assert!(fuzzy_match(title, term), "{term}");
    }
    for term in ["用应", "😀😀", "AAA"] {
        assert!(!fuzzy_match(title, term), "{term}");
    }
}

#[test]
fn search_hides_renamed_tracked_windows_and_keeps_reused_handles() {
    let original = WindowInfo {
        hwnd: 1 as _,
        process_id: 42,
        thread_id: 7,
        title: "Old".into(),
    };
    let renamed = WindowInfo {
        title: "文档 New İ".into(),
        ..original.clone()
    };
    let reused = WindowInfo {
        thread_id: 8,
        ..renamed.clone()
    };
    let tracked = ChangedWindowInfo {
        window: original,
        token: 1,
        transparency: 0,
        taskbar_hidden: false,
        container_mode: false,
        topmost: false,
    };
    let windows = [renamed, reused];
    let tracked = [tracked];
    for query in ["文W 42", "new i\u{307}", "İ", "4 2", ""] {
        let mut matches = filter_windows(&windows, &tracked, query, 0);
        assert!(
            std::ptr::eq(matches.next().unwrap(), &windows[1]),
            "{query}"
        );
        assert!(matches.next().is_none(), "{query}");
    }
    assert!(filter_windows(&windows, &tracked, "24", 0).next().is_none());
}
