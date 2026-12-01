# Gonogo

Validation for Tuphy Rust projects. Reports every invalid field at once, as [pothole](https://github.com/tuphy/pothole) errors.

```rust
use gonogo::{Validate, ValidationErrors, Validator, rules::*};

struct SignUp {
    name: String,
    email: String,
    age: Option<u8>,
}

impl Validate for SignUp {
    fn validate(&self) -> Result<(), ValidationErrors> {
        Validator::new()
            .check("name", length(&self.name, 1..=50))
            .check("email", email(&self.email))
            .check("age", optional(self.age, |age| range(age, 13..)))
            .finish()
    }
}
```

## Installation

```toml
[dependencies]
gonogo = { git = "https://github.com/tuphy/gonogo" }
```

## Rules

| Rule                      | Fails with                 | Notes                                    |
| ------------------------- | -------------------------- | ---------------------------------------- |
| `required(&opt)`          | `required`                 | `None` fails                             |
| `non_empty(&v)`           | `required`                 | strings and collections                  |
| `length(&v, 1..=50)`      | `too_short`, `too_long`    | strings count characters, not bytes      |
| `range(n, 0..100)`        | `too_small`, `too_large`   | any range syntax; `NaN` fails `invalid`  |
| `one_of(v, &["a", "b"])`  | `invalid_choice`           |                                          |
| `email(&s)`               | `invalid_email`            | practical check, not full RFC 5322       |
| `url(&s)`                 | `invalid_url`              | `scheme://host...`                       |
| `uuid(&s)`                | `invalid_uuid`             | hyphenated form                          |
| `optional(opt, \|v\| ...)`  | whatever the inner rule returns | skips `None`                     |

A custom rule is any function that returns a `Check` (`Result<(), Violation>`):

```rust
fn slug(s: &str) -> Check {
    if s.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
        Ok(())
    } else {
        Err(Violation::new("invalid_slug", "must be lowercase letters and dashes"))
    }
}
```

## Validator

```rust
let mut v = Validator::new();
v.check("name", non_empty(&self.name))           // one rule, one path
    .nested("address", &self.address)            // address.zip
    .nested("items", &self.items)                // items[2].qty — Vec<T>, Option<T>, Box<T> work too
    .each("tags", &self.tags, |t| length(t, 1..=20)); // tags[1]

if self.password != self.confirm {               // checks across fields
    v.fail("confirm", Violation::new("mismatch", "must match password"));
}
v.finish()
```

## Errors

`validate()` returns pothole's `ValidationErrors`, a list of `FieldError`s:

| Field     | Example                          |
| --------- | -------------------------------- |
| `path`    | `"items[2].qty"`                 |
| `code`    | `"too_large"` (stable, for code) |
| `message` | `"must be at most 99"`           |
| `params`  | `{"max": 99}` (for translations) |

It converts into `pothole::Error::Validation`, so `?` works in any function returning `pothole::Result`:

```rust
fn create(input: SignUp) -> pothole::Result<()> {
    input.validate()?;
    Ok(())
}
```

## With Hammock

Enable hammock's `gonogo` feature to parse and validate a JSON body in one call:

```rust
server.post("/users", |ctx: Context| async move {
    let input: SignUp = ctx.bind_valid()?;
    Ok::<_, pothole::Error>((StatusCode::CREATED, ctx.json(&input)))
});
```

An invalid body gets a `422` response:

```json
{
  "error": {
    "code": "validation_failed",
    "message": "Validation failed",
    "fields": [
      { "path": "name", "code": "too_short", "message": "must be at least 1 character", "params": { "min": 1 } }
    ]
  }
}
```

## Scope

Gonogo checks values that are already parsed. It doesn't deal with:

- parse errors (serde handles those; hammock returns them as `400`)
- HTTP status codes (hammock)
- database checks like "email taken" (return `pothole::Error::Conflict` from your handler)
- changing input (trimming, lowercasing) or async checks

## License

[MIT](LICENSE)
