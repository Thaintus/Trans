use std::borrow::Cow;
use std::fmt::Write;
use std::rc::Rc;

use crate::config::localization::tr;
use crate::window::control::{WindowIdentity, WindowInfo};

// 原标题和 PID 参与搜索，每个空白分词都必须匹配其中一项
pub fn filter_windows<'a>(
    windows: &'a [WindowInfo],
    tracked: impl Fn(WindowIdentity) -> bool + 'a,
    query: &'a str,
    self_process_id: u32,
) -> impl Iterator<Item = &'a WindowInfo> + 'a {
    let terms: Vec<_> = query
        .split_whitespace()
        .map(|term| (search_text(term), term.bytes().all(|b| b.is_ascii_digit())))
        .collect();
    let digits_only = terms.iter().all(|(_, numeric)| *numeric);
    let mut pid = String::new();
    windows
        .iter()
        .filter(move |window| window.process_id != self_process_id)
        .filter(move |window| !tracked(window.identity()))
        .filter(move |window| {
            if terms.is_empty() {
                return true;
            }
            let title = if digits_only {
                Cow::Borrowed(window.title.as_ref())
            } else {
                search_text(&window.title)
            };
            pid.clear();
            terms.iter().all(|(term, numeric)| {
                if fuzzy_match(&title, term) {
                    return true;
                }
                if !*numeric {
                    return false;
                }
                if pid.is_empty() {
                    let _ = write!(pid, "{}", window.process_id);
                }
                fuzzy_match(&pid, term)
            })
        })
}

// 中英文混排时直接忽略 ASCII 大小写，其他字符需要转换时保留完整的上下文规则
fn search_text(text: &str) -> Cow<'_, str> {
    if text.is_ascii()
        || text
            .chars()
            .all(|ch| ch.is_ascii() || ch.to_lowercase().eq(std::iter::once(ch)))
    {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(text.to_lowercase())
    }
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
    query.chars().all(|wanted| {
        remaining
            .by_ref()
            .any(|actual| actual.eq_ignore_ascii_case(&wanted))
    })
}

#[test]
fn mixed_titles_borrow_text_and_preserve_unicode_lowercase_rules() {
    assert!(matches!(search_text("文档 ABC😀"), Cow::Borrowed(_)));
    for (title, query) in [
        ("文档 ABC😀", "文b😀"),
        ("ΟΣ", "ος"),
        ("İstanbul", "i\u{307}s"),
        ("K ǅ", "kǆ"),
    ] {
        assert!(fuzzy_match(&search_text(title), &search_text(query)));
    }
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
    let tracked = |identity| identity == original.identity();
    let windows = [renamed, reused];
    for query in ["文W 42", "new i\u{307}", "İ", "4 2", ""] {
        let mut matches = filter_windows(&windows, tracked, query, 0);
        assert!(
            std::ptr::eq(matches.next().unwrap(), &windows[1]),
            "{query}"
        );
        assert!(matches.next().is_none(), "{query}");
    }
    assert!(filter_windows(&windows, tracked, "24", 0).next().is_none());
    assert!(filter_windows(&windows, tracked, "", 42).next().is_none());
    let mut other = windows[1].clone();
    other.process_id = 105;
    let choices = [windows[1].clone(), other];
    let mut matches = filter_windows(&choices, tracked, "1 5", 0);
    assert_eq!(matches.next().map(|window| window.process_id), Some(105));
    assert!(matches.next().is_none());
}
