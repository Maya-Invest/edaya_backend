#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lead {
    Worker,
    Platform,
    Account,
    Identifier,
    School,
    SchoolYear,
    SchoolFinance,
    SchoolAnalytics,
    SchoolNotifications,
    Conversation,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Route {
    pub owner: Lead,
    pub family: &'static str,
}
type Entry = ((&'static str, &'static str), Route);
include!(concat!(env!("OUT_DIR"), "/routes.rs"));

fn matches(template: &str, path: &str) -> bool {
    let mut parts = path.split('/');
    template.split('/').all(|segment| {
        parts.next().is_some_and(|value| {
            segment == value || (segment.starts_with('{') && !value.is_empty())
        })
    }) && parts.next().is_none()
}
pub fn resolve(method: &str, path: &str) -> Option<Route> {
    let path = path.split('?').next()?;
    if let Ok(i) = EXACT.binary_search_by(|e| e.0.cmp(&(method, path))) {
        return Some(EXACT[i].1);
    }
    PATTERNS
        .iter()
        .find(|((m, t), _)| *m == method && matches(t, path))
        .map(|e| e.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_method_and_path_resolves_uniquely() {
        assert_eq!(EXACT.len() + PATTERNS.len(), 786);
        for ((method, path), route) in EXACT.iter().chain(PATTERNS) {
            let example = path
                .split('/')
                .map(|v| if v.starts_with('{') { "sample" } else { v })
                .collect::<Vec<_>>()
                .join("/");
            assert_eq!(resolve(method, &example), Some(*route), "{method} {path}");
            assert!(
                PATTERNS
                    .iter()
                    .filter(|((m, p), _)| m == method && matches(p, &example))
                    .count()
                    <= 1
            );
        }
        assert!(resolve("GET", "/core/teachers//quick-login-code").is_none());
        assert_eq!(
            resolve("POST", "/core/queries/get-attendance-roster?extra=1")
                .unwrap()
                .owner,
            Lead::SchoolYear
        );
    }
}
