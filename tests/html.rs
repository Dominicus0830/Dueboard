use dueboard::html::{escape, safe_url};

#[test]
fn script_tags_from_announcements_are_escaped() {
    assert_eq!(
        escape("<script>alert('x')</script>"),
        "&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt;"
    );
}

#[test]
fn quotes_and_ampersands_are_escaped_for_attributes() {
    assert_eq!(escape(r#"a & "b""#), "a &amp; &quot;b&quot;");
}

#[test]
fn only_http_links_are_allowed() {
    assert_eq!(
        safe_url("https://e-campus.khu.ac.kr/courses/1"),
        Some("https://e-campus.khu.ac.kr/courses/1")
    );
    assert_eq!(safe_url("javascript:alert(1)"), None);
    assert_eq!(safe_url(" JavaScript:alert(1)"), None);
    assert_eq!(safe_url("data:text/html,hi"), None);
}
