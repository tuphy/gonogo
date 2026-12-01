//! Built-in rules. Each returns a [`Check`] to pass to [`Validator::check`](crate::Validator::check).
//!
//! A custom rule is any function returning a [`Check`].

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt::Display;
use std::ops::{Bound, RangeBounds};

use crate::{Check, Param, Violation};

/// Something with a length: strings (counted in characters) and collections.
pub trait Length {
    /// The unit used in messages, as `[singular, plural]`, e.g. `["character", "characters"]`.
    const UNIT: [&'static str; 2];

    fn length(&self) -> usize;
}

impl Length for str {
    const UNIT: [&'static str; 2] = ["character", "characters"];

    fn length(&self) -> usize {
        self.chars().count()
    }
}

impl Length for String {
    const UNIT: [&'static str; 2] = ["character", "characters"];

    fn length(&self) -> usize {
        self.as_str().length()
    }
}

macro_rules! collection_length {
    ($($t:ty => [$($g:tt)*]),*) => {
        $(impl<$($g)*> Length for $t {
            const UNIT: [&'static str; 2] = ["item", "items"];

            fn length(&self) -> usize {
                self.len()
            }
        })*
    };
}

collection_length!(
    [T] => [T],
    Vec<T> => [T],
    VecDeque<T> => [T],
    HashSet<T, S> => [T, S],
    BTreeSet<T> => [T],
    HashMap<K, V, S> => [K, V, S],
    BTreeMap<K, V> => [K, V]
);

impl<T: Length + ?Sized> Length for &T {
    const UNIT: [&'static str; 2] = T::UNIT;

    fn length(&self) -> usize {
        (**self).length()
    }
}

/// Fails with `required` if `value` is `None`.
pub fn required<T>(value: &Option<T>) -> Check {
    match value {
        Some(_) => Ok(()),
        None => Err(Violation::new("required", "is required")),
    }
}

/// Fails with `required` if `value` has a length of zero.
pub fn non_empty<T: Length + ?Sized>(value: &T) -> Check {
    if value.length() == 0 {
        Err(Violation::new("required", "must not be empty"))
    } else {
        Ok(())
    }
}

/// Runs `rule` only if `value` is `Some`.
///
/// ```
/// # use gonogo::rules::*;
/// let nickname: Option<String> = None;
/// assert!(optional(nickname.as_deref(), |n| length(n, 1..=20)).is_ok());
/// ```
pub fn optional<T>(value: Option<T>, rule: impl FnOnce(T) -> Check) -> Check {
    value.map_or(Ok(()), rule)
}

/// Fails with `too_short` or `too_long` if the length is outside `bounds`.
///
/// Strings are counted in characters, not bytes.
///
/// ```
/// # use gonogo::rules::*;
/// assert!(length("héllo", 1..=5).is_ok());
/// assert!(length(&vec![1, 2, 3], ..3).is_err());
/// ```
pub fn length<T: Length + ?Sized>(value: &T, bounds: impl RangeBounds<usize>) -> Check {
    let len = value.length();
    let min = match bounds.start_bound() {
        Bound::Included(&n) => n,
        Bound::Excluded(&n) => n + 1,
        Bound::Unbounded => 0,
    };
    let max = match bounds.end_bound() {
        Bound::Included(&n) => Some(n),
        Bound::Excluded(&n) => Some(n.saturating_sub(1)),
        Bound::Unbounded => None,
    };

    if len < min {
        return Err(Violation::new(
            "too_short",
            format!("must be at least {min} {}", unit::<T>(min)),
        )
        .with_param("min", min));
    }
    if let Some(max) = max.filter(|&max| len > max) {
        return Err(Violation::new(
            "too_long",
            format!("must be at most {max} {}", unit::<T>(max)),
        )
        .with_param("max", max));
    }
    Ok(())
}

fn unit<T: Length + ?Sized>(n: usize) -> &'static str {
    T::UNIT[usize::from(n != 1)]
}

/// Fails with `too_small` or `too_large` if `value` is outside `bounds`,
/// or `invalid` if it can't be compared (e.g. `NaN`).
///
/// ```
/// # use gonogo::rules::*;
/// assert!(range(5, 1..=10).is_ok());
/// assert!(range(0.0, 0.0..).is_ok());
/// assert!(range(f64::NAN, 0.0..).is_err());
/// ```
pub fn range<T>(value: T, bounds: impl RangeBounds<T>) -> Check
where
    T: PartialOrd + Copy + Display + Into<Param>,
{
    if value.partial_cmp(&value).is_none() {
        return Err(Violation::new("invalid", "must be a number"));
    }
    match bounds.start_bound() {
        Bound::Included(&min) if value < min => {
            return Err(
                Violation::new("too_small", format!("must be at least {min}"))
                    .with_param("min", min),
            );
        }
        Bound::Excluded(&min) if value <= min => {
            return Err(
                Violation::new("too_small", format!("must be greater than {min}"))
                    .with_param("min", min)
                    .with_param("exclusive", true),
            );
        }
        _ => {}
    }
    match bounds.end_bound() {
        Bound::Included(&max) if value > max => Err(Violation::new(
            "too_large",
            format!("must be at most {max}"),
        )
        .with_param("max", max)),
        Bound::Excluded(&max) if value >= max => Err(Violation::new(
            "too_large",
            format!("must be less than {max}"),
        )
        .with_param("max", max)
        .with_param("exclusive", true)),
        _ => Ok(()),
    }
}

/// Fails with `invalid_choice` if `value` isn't in `allowed`.
///
/// ```
/// # use gonogo::rules::*;
/// let role = String::from("admin");
/// assert!(one_of(role.as_str(), &["admin", "member"]).is_ok());
/// ```
pub fn one_of<T>(value: T, allowed: &[T]) -> Check
where
    T: PartialEq + Clone + Into<Param>,
{
    if allowed.contains(&value) {
        return Ok(());
    }
    let allowed = Param::List(allowed.iter().cloned().map(Into::into).collect());
    Err(
        Violation::new("invalid_choice", format!("must be one of: {allowed}"))
            .with_param("allowed", allowed),
    )
}

/// Fails with `invalid_email` unless `value` looks like `local@domain.tld`.
///
/// A practical check, not full RFC 5322: no quoted local parts or IP-literal domains.
pub fn email(value: &str) -> Check {
    if is_email(value) {
        Ok(())
    } else {
        Err(Violation::new(
            "invalid_email",
            "must be a valid email address",
        ))
    }
}

fn is_email(value: &str) -> bool {
    if value.len() > 254 || value.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    let local_ok = !local.is_empty()
        && local.len() <= 64
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..");
    let labels: Vec<&str> = domain.split('.').collect();
    let domain_ok = labels.len() >= 2
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_alphanumeric() || c == '-')
        });
    local_ok && domain_ok
}

/// Fails with `invalid_url` unless `value` is `scheme://host...`, e.g. `https://example.com/a?b`.
pub fn url(value: &str) -> Check {
    if is_url(value) {
        Ok(())
    } else {
        Err(Violation::new("invalid_url", "must be a valid URL"))
    }
}

fn is_url(value: &str) -> bool {
    if value.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some((scheme, rest)) = value.split_once("://") else {
        return false;
    };
    let mut scheme_chars = scheme.chars();
    let scheme_ok = scheme_chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && scheme_chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = match host_port.rsplit_once(':') {
        // Keep IPv6 literals like `[::1]` intact.
        Some((host, port)) if !host_port.ends_with(']') => {
            if !port.chars().all(|c| c.is_ascii_digit()) {
                return false;
            }
            host
        }
        _ => host_port,
    };
    scheme_ok && !host.is_empty()
}

/// Fails with `invalid_uuid` unless `value` is a hyphenated UUID, e.g. `67e55044-10b1-426f-9247-bb680e5fe0c8`.
pub fn uuid(value: &str) -> Check {
    let ok = value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        });
    if ok {
        Ok(())
    } else {
        Err(Violation::new("invalid_uuid", "must be a valid UUID"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(check: Check) -> String {
        check.unwrap_err().code.into_owned()
    }

    #[test]
    fn length_counts_chars_and_normalizes_bounds() {
        assert!(length("ééé", ..=3).is_ok());
        assert_eq!(code(length("", 1..)), "too_short");
        assert_eq!(code(length("abc", ..3)), "too_long");
        assert!(length("abc", 2..4).is_ok());
        let err = length(&vec![1], 2..).unwrap_err();
        assert_eq!(err.message, "must be at least 2 items");
        assert_eq!(err.params["min"], Param::UInt(2));
        assert_eq!(
            length("", 1..).unwrap_err().message,
            "must be at least 1 character"
        );
    }

    #[test]
    fn range_handles_inclusive_and_exclusive() {
        assert!(range(10, 1..=10).is_ok());
        assert_eq!(code(range(10, 1..10)), "too_large");
        assert_eq!(code(range(0.0, ..0.0)), "too_large");
        assert_eq!(code(range(-1i32, 0..)), "too_small");
        assert_eq!(code(range(f64::NAN, ..)), "invalid");
        let err = range(0.5, (Bound::Excluded(0.5), Bound::Unbounded)).unwrap_err();
        assert_eq!(err.message, "must be greater than 0.5");
    }

    #[test]
    fn one_of_lists_allowed_values() {
        let err = one_of("x", &["a", "b"]).unwrap_err();
        assert_eq!(err.message, "must be one of: a, b");
    }

    #[test]
    fn emails() {
        for ok in ["a@b.co", "first.last+tag@sub.example.com", "ü@exämple.de"] {
            assert!(email(ok).is_ok(), "{ok}");
        }
        for bad in [
            "", "a", "a@b", "@b.co", "a@@b.co", "a@b..co", ".a@b.co", "a b@c.co", "a@-b.co",
        ] {
            assert!(email(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn urls() {
        for ok in [
            "https://example.com",
            "http://localhost:3000/a?b=c#d",
            "postgres://user:pw@db:5432/app",
            "http://[::1]/",
        ] {
            assert!(url(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "example.com",
            "https://",
            "1http://a.b",
            "http://a b",
            "http://a:x/",
        ] {
            assert!(url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn uuids() {
        assert!(uuid("67e55044-10b1-426f-9247-bb680e5fe0c8").is_ok());
        assert!(uuid("67E55044-10B1-426F-9247-BB680E5FE0C8").is_ok());
        assert!(uuid("67e5504410b1426f9247bb680e5fe0c8").is_err());
        assert!(uuid("67e55044-10b1-426f-9247-bb680e5fe0cz").is_err());
    }
}
