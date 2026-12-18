/// Splits a `;`- or `,`-separated list, trimming entries and skipping empty ones.
///
/// ```
/// use asp_dot_rust::utils::split_list;
///
/// let entries: Vec<&str> = split_list(" 0.0.0.0; ::,, 127.0.0.1 ").collect();
/// assert_eq!(entries, ["0.0.0.0", "::", "127.0.0.1"]);
/// ```
pub fn split_list(value: &str) -> impl Iterator<Item = &str> {
    value.split([';', ',']).map(str::trim).filter(|entry| !entry.is_empty())
}
