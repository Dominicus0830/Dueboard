use std::collections::BTreeSet;

use crate::domain::{Item, Kind};

fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn numbers(s: &str) -> BTreeSet<String> {
    s.split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .map(|p| p.trim_start_matches('0').to_string())
        .collect()
}

/// 한쪽 제목이 다른 쪽을 포함하고, 짧은 쪽의 숫자가 모두 긴 쪽에도 있으면 같은 일정으로 본다.
/// ("과제 1"과 "과제 12"는 다르다.)
pub fn similar_title(a: &str, b: &str) -> bool {
    let (na, nb) = (normalize(a), normalize(b));
    if na.is_empty() || nb.is_empty() {
        return false;
    }
    let (short, long, short_raw, long_raw) = if na.chars().count() <= nb.chars().count() {
        (&na, &nb, a, b)
    } else {
        (&nb, &na, b, a)
    };
    long.contains(short.as_str()) && numbers(short_raw).is_subset(&numbers(long_raw))
}

/// "미분방정식(02분반)"과 "미분방정식"은 같은 과목.
pub fn same_course(a: &str, b: &str) -> bool {
    let (na, nb) = (normalize(a), normalize(b));
    !na.is_empty() && !nb.is_empty() && (na.contains(&nb) || nb.contains(&na))
}

fn is_duplicate(a: &Item, b: &Item) -> bool {
    same_course(&a.course, &b.course)
        && a.due.date_naive() == b.due.date_naive()
        && similar_title(&a.title, &b.title)
}

/// base(Canvas/캘린더)와 공지에서 뽑은 항목을 합친다.
///
/// - 같은 과목·같은 날·비슷한 제목이면 더 믿을 만한 출처 하나만 남긴다.
/// - 연장 공지는 맞는 과제의 마감을 늦추고 원래 마감을 남긴다. 더 이른 날짜로의 "연장"은 무시한다.
pub fn merge(base: Vec<Item>, mut extracted: Vec<Item>) -> Vec<Item> {
    let mut out = base;
    // 믿을 만한 출처(Llm)가 먼저 들어가야 Regex 중복이 버려진다.
    extracted.sort_by_key(|i| i.source);

    for e in extracted {
        if e.kind == Kind::Extension {
            let target = out.iter_mut().find(|r| {
                r.kind != Kind::Extension
                    && same_course(&r.course, &e.course)
                    && similar_title(&r.title, &e.title)
            });
            if let Some(r) = target {
                if e.due > r.due {
                    r.original_due = r.original_due.or(Some(r.due));
                    r.due = e.due;
                }
                continue;
            }
        }
        if out.iter().any(|r| is_duplicate(r, &e)) {
            continue;
        }
        out.push(e);
    }
    out
}
