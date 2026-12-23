//! Single-value custom properties. A fallback is another complete value.
//! No string concatenation, resource loading or token-stream expansion.
use std::collections::BTreeMap;

pub(super) const MISSING: &str = "Undefined or cyclic custom property";
const LIMIT: &str = "Custom property limit exceeded";
const SYNTAX: &str = "Expected a simple CSS token or a complete var() expression";
const MAX_NAMES: usize = 64;
type Environment = BTreeMap<String, String>;

pub(super) fn valid_name(name: &str) -> bool {
    name.len() <= 128
        && name.strip_prefix("--").is_some_and(|tail| {
            !tail.is_empty()
                && tail
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
}

struct Value<'a> {
    // Include even unused fallback dependencies in the cycle graph.
    names: Vec<&'a str>,
    literal: Option<&'a str>,
}

impl<'a> Value<'a> {
    fn parse(mut raw: &'a str) -> Result<Self, &'static str> {
        if raw.len() > 1024 {
            return Err(LIMIT);
        }
        let mut names = Vec::new();
        loop {
            raw = raw.trim_ascii();
            if !raw.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("var(")) {
                if !raw
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"#.%+-_".contains(&b))
                    || ["revert", "revert-layer", "inherit", "unset", "initial"]
                        .iter()
                        .any(|v| raw.eq_ignore_ascii_case(v))
                {
                    return Err(SYNTAX);
                }
                return Ok(Self {
                    names,
                    literal: Some(raw),
                });
            }
            if names.len() == 16 {
                return Err(LIMIT);
            }
            let inner = raw[4..].strip_suffix(')').ok_or(SYNTAX)?;
            let mut parts = inner.splitn(2, ',');
            let name = parts.next().unwrap_or_default().trim_ascii();
            if !valid_name(name) {
                return Err(SYNTAX);
            }
            names.push(name);
            match parts.next() {
                Some(rest) => raw = rest,
                None => {
                    return Ok(Self {
                        names,
                        literal: None,
                    });
                }
            }
        }
    }

    fn evaluate(&self, env: &Environment) -> Option<String> {
        self.names
            .iter()
            .find_map(|name| env.get(*name))
            .cloned()
            .or_else(|| self.literal.map(str::to_owned))
    }
}

pub(super) fn resolve(value: &str, env: &Environment) -> Result<String, &'static str> {
    Value::parse(value)?.evaluate(env).ok_or(MISSING)
}

pub(super) fn compute(
    parent: &Environment,
    local: &Environment,
) -> Result<Environment, &'static str> {
    if local.len() > MAX_NAMES {
        return Err(LIMIT);
    }
    let mut env = parent.clone();
    let mut values = Vec::new();
    let mut indices = BTreeMap::new();
    for (name, raw) in local {
        if !valid_name(name) {
            return Err(SYNTAX);
        }
        if raw.eq_ignore_ascii_case("inherit") || raw.eq_ignore_ascii_case("unset") {
            continue;
        }
        env.remove(name);
        if !raw.eq_ignore_ascii_case("initial") {
            indices.insert(name.as_str(), values.len());
            values.push((name, Value::parse(raw)?));
        }
    }
    if env.len() + values.len() > MAX_NAMES {
        return Err(LIMIT);
    }

    // Transitive closure over at most 64 nodes. Mark only members of a
    // cycle invalid. Dependents may still recover through their own fallback.
    let mut reach = [0u64; MAX_NAMES];
    for (i, (_, value)) in values.iter().enumerate() {
        for dep in &value.names {
            if let Some(index) = indices.get(dep) {
                reach[i] |= 1u64 << index;
            }
        }
    }
    for k in 0..values.len() {
        for i in 0..values.len() {
            if reach[i] & (1 << k) != 0 {
                reach[i] |= reach[k];
            }
        }
    }
    let mut pending = 0u64;
    for (i, edges) in reach.iter().enumerate().take(values.len()) {
        if edges & (1 << i) == 0 {
            pending |= 1 << i;
        }
    }
    while pending != 0 {
        for (i, (name, value)) in values.iter().enumerate() {
            if pending & (1 << i) != 0 && reach[i] & pending == 0 {
                if let Some(result) = value.evaluate(&env) {
                    env.insert((*name).clone(), result);
                }
                pending &= !(1 << i);
            }
        }
    }
    Ok(env)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(pairs: &[(&str, &str)]) -> Environment {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn fallback_edges_invalidate_cycles_but_not_their_dependents() {
        let env = compute(
            &Environment::new(),
            &tokens(&[
                ("--a", "var(--ok, var(--b))"),
                ("--b", "var(--a, green)"),
                ("--ok", "red"),
                ("--c", "var(--a, var(--missing, blue))"),
                ("--self", "var(--self, red)"),
            ]),
        )
        .unwrap();
        assert_eq!(env, tokens(&[("--ok", "red"), ("--c", "blue")]));
        assert_eq!(resolve("var(--self)", &env), Err(MISSING));
    }

    #[test]
    fn inherited_values_are_frozen_and_empty_fallback_is_defined() {
        let parent = compute(
            &Environment::new(),
            &tokens(&[
                ("--A", "red"),
                ("--a", "var(--A)"),
                ("--e", "var(--empty,)"),
            ]),
        )
        .unwrap();
        let env = compute(&parent, &tokens(&[("--A", "initial"), ("--a", "inherit")])).unwrap();
        assert_eq!(resolve("VAR(--A, var(--a))", &env).unwrap(), "red");
        assert_eq!(resolve("var(--e, green)", &env).unwrap(), "");
    }

    #[test]
    fn bounded_chains_and_grammar() {
        let mut local = Environment::new();
        for i in 0..64 {
            local.insert(format!("--{i}"), format!("var(--{}, red)", i + 1));
        }
        assert_eq!(compute(&Environment::new(), &local).unwrap()["--0"], "red");
        local.insert("--64".into(), "blue".into());
        assert_eq!(compute(&Environment::new(), &local), Err(LIMIT));
        let nested = |n| format!("{}red{}", "var(--x,".repeat(n), ")".repeat(n));
        assert_eq!(resolve(&nested(16), &Environment::new()).unwrap(), "red");
        assert_eq!(resolve(&nested(17), &Environment::new()), Err(LIMIT));
        for value in [
            "var(--x)pt",
            "var(x)",
            "var(--x, var(--y)",
            "var(--x, calc(1pt))",
        ] {
            assert_eq!(resolve(value, &Environment::new()), Err(SYNTAX));
        }
    }
}
