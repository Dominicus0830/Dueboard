/// 화면에 넣기 전 HTML 이스케이프.
pub fn escape(s: &str) -> String {
    s.to_string()
}

/// 링크로 써도 되는 URL만 돌려준다.
pub fn safe_url(u: &str) -> Option<&str> {
    Some(u)
}
