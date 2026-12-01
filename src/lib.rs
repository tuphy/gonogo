//! Gonogo: validation for Tuphy Rust projects.
//!
//! Implement [`Validate`] with a [`Validator`] and the functions in [`rules`].
//! Errors are [`pothole`] types, so `value.validate()?` works in any function
//! returning `pothole::Result`.
//!
//! ```
//! use gonogo::{Validate, ValidationErrors, Validator, rules::*};
//!
//! struct SignUp {
//!     name: String,
//!     email: String,
//!     age: Option<u8>,
//! }
//!
//! impl Validate for SignUp {
//!     fn validate(&self) -> Result<(), ValidationErrors> {
//!         Validator::new()
//!             .check("name", length(&self.name, 1..=50))
//!             .check("email", email(&self.email))
//!             .check("age", optional(self.age, |age| range(age, 13..)))
//!             .finish()
//!     }
//! }
//!
//! let errors = SignUp { name: "".into(), email: "ada".into(), age: Some(9) }
//!     .validate()
//!     .unwrap_err();
//! assert_eq!(errors.len(), 3);
//! ```

use std::borrow::Cow;
use std::collections::BTreeMap;

pub use pothole::{FieldError, Param, ValidationErrors};

pub mod rules;

/// A type that can check its own values.
pub trait Validate {
    /// Returns every problem found, not just the first.
    fn validate(&self) -> Result<(), ValidationErrors>;
}

/// The result of a single rule.
pub type Check = Result<(), Violation>;

/// A failed rule: a [`FieldError`] that doesn't know its path yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Violation {
    pub code: Cow<'static, str>,
    pub message: Cow<'static, str>,
    pub params: BTreeMap<Cow<'static, str>, Param>,
}

impl Violation {
    pub fn new(code: impl Into<Cow<'static, str>>, message: impl Into<Cow<'static, str>>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            params: BTreeMap::new(),
        }
    }

    pub fn with_param(
        mut self,
        name: impl Into<Cow<'static, str>>,
        value: impl Into<Param>,
    ) -> Self {
        self.params.insert(name.into(), value.into());
        self
    }

    /// Attaches a path, turning this into a [`FieldError`].
    pub fn at(self, path: impl Into<String>) -> FieldError {
        FieldError {
            path: path.into(),
            code: self.code,
            message: self.message,
            params: self.params,
        }
    }
}

/// Collects rule results for a value, tagging each failure with its path.
#[derive(Debug, Default)]
pub struct Validator {
    errors: ValidationErrors,
}

impl Validator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records `result` under `path` if it failed.
    pub fn check(&mut self, path: &str, result: Check) -> &mut Self {
        if let Err(violation) = result {
            self.errors.push(violation.at(path));
        }
        self
    }

    /// Records a failure under `path`. Use for checks that span several fields.
    pub fn fail(&mut self, path: &str, violation: Violation) -> &mut Self {
        self.check(path, Err(violation))
    }

    /// Validates a nested value, prefixing its error paths with `path`.
    ///
    /// Works with anything that implements [`Validate`], including `Option<T>`
    /// (skipped when `None`) and `Vec<T>` (paths like `items[2].qty`).
    pub fn nested<T: Validate + ?Sized>(&mut self, path: &str, value: &T) -> &mut Self {
        if let Err(errors) = value.validate() {
            self.errors.extend(errors.into_iter().map(|mut e| {
                e.path = join(path, &e.path);
                e
            }));
        }
        self
    }

    /// Runs `rule` on each item, recording failures under `path[i]`.
    pub fn each<I, F>(&mut self, path: &str, items: I, mut rule: F) -> &mut Self
    where
        I: IntoIterator,
        F: FnMut(I::Item) -> Check,
    {
        for (i, item) in items.into_iter().enumerate() {
            if let Err(violation) = rule(item) {
                self.errors.push(violation.at(format!("{path}[{i}]")));
            }
        }
        self
    }

    /// `Ok(())` if nothing failed, otherwise every recorded error.
    ///
    /// Takes the errors out, leaving the validator empty.
    pub fn finish(&mut self) -> Result<(), ValidationErrors> {
        std::mem::take(&mut self.errors).into_result()
    }
}

fn join(prefix: &str, path: &str) -> String {
    if prefix.is_empty() {
        path.to_owned()
    } else if path.is_empty() {
        prefix.to_owned()
    } else if path.starts_with('[') {
        format!("{prefix}{path}")
    } else {
        format!("{prefix}.{path}")
    }
}

impl<T: Validate + ?Sized> Validate for &T {
    fn validate(&self) -> Result<(), ValidationErrors> {
        (**self).validate()
    }
}

impl<T: Validate + ?Sized> Validate for Box<T> {
    fn validate(&self) -> Result<(), ValidationErrors> {
        (**self).validate()
    }
}

impl<T: Validate> Validate for Option<T> {
    fn validate(&self) -> Result<(), ValidationErrors> {
        match self {
            Some(value) => value.validate(),
            None => Ok(()),
        }
    }
}

impl<T: Validate> Validate for [T] {
    fn validate(&self) -> Result<(), ValidationErrors> {
        let mut v = Validator::new();
        for (i, item) in self.iter().enumerate() {
            v.nested(&format!("[{i}]"), item);
        }
        v.finish()
    }
}

impl<T: Validate> Validate for Vec<T> {
    fn validate(&self) -> Result<(), ValidationErrors> {
        self.as_slice().validate()
    }
}

#[cfg(test)]
mod tests {
    use super::rules::*;
    use super::*;

    struct Item {
        sku: String,
        qty: u32,
    }

    impl Validate for Item {
        fn validate(&self) -> Result<(), ValidationErrors> {
            Validator::new()
                .check("sku", non_empty(&self.sku))
                .check("qty", range(self.qty, 1..=99))
                .finish()
        }
    }

    struct Order {
        items: Vec<Item>,
        gift: Option<Box<Item>>,
        tags: Vec<String>,
        password: String,
        confirm: String,
    }

    impl Validate for Order {
        fn validate(&self) -> Result<(), ValidationErrors> {
            let mut v = Validator::new();
            v.check("items", non_empty(&self.items))
                .nested("items", &self.items)
                .nested("gift", &self.gift)
                .each("tags", &self.tags, |t| length(t, 1..=3));
            if self.password != self.confirm {
                v.fail("confirm", Violation::new("mismatch", "must match password"));
            }
            v.finish()
        }
    }

    fn paths(errors: &ValidationErrors) -> Vec<(&str, &str)> {
        errors
            .iter()
            .map(|e| (e.path.as_str(), e.code.as_ref()))
            .collect()
    }

    #[test]
    fn collects_nested_paths() {
        let order = Order {
            items: vec![
                Item {
                    sku: "a".into(),
                    qty: 1,
                },
                Item {
                    sku: "".into(),
                    qty: 100,
                },
            ],
            gift: Some(Box::new(Item {
                sku: "g".into(),
                qty: 0,
            })),
            tags: vec!["ok".into(), "toolong".into()],
            password: "a".into(),
            confirm: "b".into(),
        };
        let errors = order.validate().unwrap_err();
        assert_eq!(
            paths(&errors),
            [
                ("items[1].sku", "required"),
                ("items[1].qty", "too_large"),
                ("gift.qty", "too_small"),
                ("tags[1]", "too_long"),
                ("confirm", "mismatch"),
            ]
        );
    }

    #[test]
    fn passes_valid_value() {
        let order = Order {
            items: vec![Item {
                sku: "a".into(),
                qty: 1,
            }],
            gift: None,
            tags: vec![],
            password: "a".into(),
            confirm: "a".into(),
        };
        assert!(order.validate().is_ok());
    }

    #[test]
    fn converts_into_pothole_error() {
        fn handler() -> pothole::Result<()> {
            Item {
                sku: "".into(),
                qty: 1,
            }
            .validate()?;
            Ok(())
        }
        assert!(matches!(handler(), Err(pothole::Error::Validation(e)) if e.len() == 1));
    }
}
