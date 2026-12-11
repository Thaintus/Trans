use std::collections::HashSet;

use crate::localization::tr;
use crate::window_control::{ChangedWindowInfo, WindowInfo};

// 原标题和 PID 参与搜索，每个空白分词都必须匹配其中一项
pub fn filter_windows(
    windows: &[WindowInfo],
    tracked: &[ChangedWindowInfo],
    query: &str,
    self_process_id: u32,
) -> Vec<WindowInfo> {
    let tracked: HashSet<_> = tracked.iter().map(|row| row.window.identity()).collect();
    let terms: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
    windows
        .iter()
        .filter(|window| window.process_id != self_process_id)
        .filter(|window| !tracked.contains(&window.identity()))
        .filter(|window| {
            if terms.is_empty() {
                return true;
            }
            let title = window.title.to_lowercase();
            let process_id = window.process_id.to_string();
            terms
                .iter()
                .all(|term| fuzzy_match(&title, term) || fuzzy_match(&process_id, term))
        })
        .cloned()
        .collect()
}

pub fn display_title(window: &WindowInfo) -> String {
    if window.title.trim().is_empty() {
        tr("无标题窗口", "Untitled window").into()
    } else {
        window.title.replace(['\r', '\n', '\t'], " ")
    }
}

fn fuzzy_match(text: &str, query: &str) -> bool {
    let mut remaining = text.chars();
    query
        .chars()
        .all(|wanted| remaining.by_ref().any(|actual| actual == wanted))
}

#[test]
fn fuzzy_search_preserves_character_order_and_multiplicity() {
    let title = "应用 A😀A";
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
    for query in ["文W 42", "new i\u{307}", "İ"] {
        let matches = filter_windows(&windows, &tracked, query, 0);
        assert_eq!(matches.len(), 1, "{query}");
        assert_eq!(matches[0].identity(), windows[1].identity());
    }
}
