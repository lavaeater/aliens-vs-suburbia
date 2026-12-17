use serde::{Deserialize, Serialize};

use super::facts_resource::Facts;

/// Numeric comparison operator. `op.apply(a, b)` reads "a <op> b".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NumOp {
    Lt,
    Gt,
    Eq,
    /// At most (`<=`).
    Le,
    /// At least (`>=`).
    Ge,
    /// Anything but (`!=`).
    Ne,
}

impl NumOp {
    pub const fn apply_i64(self, a: i64, b: i64) -> bool {
        match self {
            Self::Lt => a < b,
            Self::Gt => a > b,
            Self::Eq => a == b,
            Self::Le => a <= b,
            Self::Ge => a >= b,
            Self::Ne => a != b,
        }
    }

    pub fn apply_f32(self, a: f32, b: f32) -> bool {
        match self {
            Self::Lt => a < b,
            Self::Gt => a > b,
            Self::Eq => (a - b).abs() < f32::EPSILON,
            Self::Le => a <= b,
            Self::Ge => a >= b,
            Self::Ne => (a - b).abs() >= f32::EPSILON,
        }
    }

    pub const fn apply_usize(self, a: usize, b: usize) -> bool {
        match self {
            Self::Lt => a < b,
            Self::Gt => a > b,
            Self::Eq => a == b,
            Self::Le => a <= b,
            Self::Ge => a >= b,
            Self::Ne => a != b,
        }
    }

    const fn symbol(self) -> &'static str {
        match self {
            Self::Lt => "<",
            Self::Gt => ">",
            Self::Eq => "==",
            Self::Le => "<=",
            Self::Ge => ">=",
            Self::Ne => "!=",
        }
    }
}

/// A predicate over the [`Facts`] store. The Rust analog of Kotlin's `Criterion` sealed
/// hierarchy, collapsed into a single serializable enum keyed on `{ scope, op, value }`.
///
/// "Any"/"All" variants run over a key pattern via [`Facts::query`] (the `factsFor` analog);
/// the single variants read one key, treating a missing fact as its type default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Criterion {
    BoolIs {
        key: String,
        expected: bool,
    },
    AnyBool {
        pattern: String,
        expected: bool,
    },
    AllBool {
        pattern: String,
        expected: bool,
    },

    IntCmp {
        key: String,
        op: NumOp,
        value: i64,
    },
    AnyIntCmp {
        pattern: String,
        op: NumOp,
        value: i64,
    },
    AllIntCmp {
        pattern: String,
        op: NumOp,
        value: i64,
    },
    IntVsInt {
        lhs: String,
        op: NumOp,
        rhs: String,
    },

    FloatCmp {
        key: String,
        op: NumOp,
        value: f32,
    },

    TextEq {
        key: String,
        value: String,
    },
    TextContains {
        key: String,
        value: String,
    },
    AnyTextEq {
        pattern: String,
        value: String,
    },
    AllTextEq {
        pattern: String,
        value: String,
    },

    ListContains {
        key: String,
        value: String,
    },
    ListSize {
        key: String,
        op: NumOp,
        value: usize,
    },

    SetContains {
        key: String,
        value: String,
    },
    SetSize {
        key: String,
        op: NumOp,
        value: usize,
    },

    /// Passes when any of these passes (none = never): `AnyOf([BoolIs(..), IntCmp(..)])`.
    AnyOf(Vec<Criterion>),
    /// Passes when every one of these passes (none = always); for a group inside `AnyOf`.
    AllOf(Vec<Criterion>),
    /// Passes when this one doesn't: `Not(BoolIs(key: "Destroyed.gate", expected: true))`.
    Not(Box<Criterion>),
}

/// `(a or b)`, `(a and b)`.
fn group(list: &[Criterion], joint: &str) -> String {
    let parts: Vec<String> = list.iter().map(Criterion::describe).collect();
    format!("({})", parts.join(joint))
}

impl Criterion {
    pub fn evaluate(&self, facts: &Facts) -> bool {
        match self {
            Self::BoolIs { key, expected } => facts.bool(key) == *expected,
            Self::AnyBool { pattern, expected } => facts
                .query(pattern)
                .filter_map(|(_, v)| v.as_bool())
                .any(|b| b == *expected),
            Self::AllBool { pattern, expected } => {
                let mut bools = facts
                    .query(pattern)
                    .filter_map(|(_, v)| v.as_bool())
                    .peekable();
                // vacuously false when there are no matching bool facts, matching the
                // intent that "all X are true" requires at least one X.
                bools.peek().is_some() && bools.all(|b| b == *expected)
            }

            Self::IntCmp { key, op, value } => op.apply_i64(facts.int(key), *value),
            Self::AnyIntCmp { pattern, op, value } => facts
                .query(pattern)
                .filter_map(|(_, v)| v.as_int())
                .any(|i| op.apply_i64(i, *value)),
            Self::AllIntCmp { pattern, op, value } => {
                let mut ints = facts
                    .query(pattern)
                    .filter_map(|(_, v)| v.as_int())
                    .peekable();
                ints.peek().is_some() && ints.all(|i| op.apply_i64(i, *value))
            }
            Self::IntVsInt { lhs, op, rhs } => op.apply_i64(facts.int(lhs), facts.int(rhs)),

            Self::FloatCmp { key, op, value } => op.apply_f32(facts.float(key), *value),

            Self::TextEq { key, value } => facts.text(key) == value,
            Self::TextContains { key, value } => facts.text(key).contains(value.as_str()),
            Self::AnyTextEq { pattern, value } => facts
                .query(pattern)
                .filter_map(|(_, v)| v.as_text())
                .any(|t| t == value),
            Self::AllTextEq { pattern, value } => {
                let mut texts = facts
                    .query(pattern)
                    .filter_map(|(_, v)| v.as_text())
                    .peekable();
                texts.peek().is_some() && texts.all(|t| t == value)
            }

            Self::ListContains { key, value } => facts.text_list(key).iter().any(|v| v == value),
            Self::ListSize { key, op, value } => op.apply_usize(facts.text_list(key).len(), *value),

            Self::SetContains { key, value } => facts.text_set_contains(key, value),
            Self::SetSize { key, op, value } => op.apply_usize(facts.text_set_len(key), *value),

            Self::AnyOf(any) => any.iter().any(|c| c.evaluate(facts)),
            Self::AllOf(all) => all.iter().all(|c| c.evaluate(facts)),
            Self::Not(not) => !not.evaluate(facts),
        }
    }

    /// The criteria inside this one, for walking a nested criterion (`AnyOf`, `AllOf`,
    /// `Not`); empty for the rest.
    pub fn inner(&self) -> &[Criterion] {
        match self {
            Self::AnyOf(list) | Self::AllOf(list) => list,
            Self::Not(one) => std::slice::from_ref(one.as_ref()),
            _ => &[],
        }
    }

    /// What the criterion asks, for people: `CurrentWave == 2`, `LevelStarted is true`,
    /// `any Objective.* is false`. Used by the story debug panel.
    pub fn describe(&self) -> String {
        let truth = |b: &bool| if *b { "true" } else { "false" };
        match self {
            Self::BoolIs { key, expected } => format!("{key} is {}", truth(expected)),
            Self::AnyBool { pattern, expected } => format!("any {pattern} is {}", truth(expected)),
            Self::AllBool { pattern, expected } => format!("all {pattern} are {}", truth(expected)),
            Self::IntCmp { key, op, value } => format!("{key} {} {value}", op.symbol()),
            Self::AnyIntCmp { pattern, op, value } => {
                format!("any {pattern} {} {value}", op.symbol())
            }
            Self::AllIntCmp { pattern, op, value } => {
                format!("all {pattern} {} {value}", op.symbol())
            }
            Self::IntVsInt { lhs, op, rhs } => format!("{lhs} {} {rhs}", op.symbol()),
            Self::FloatCmp { key, op, value } => format!("{key} {} {value}", op.symbol()),
            Self::TextEq { key, value } => format!("{key} == \"{value}\""),
            Self::TextContains { key, value } => format!("{key} contains \"{value}\""),
            Self::AnyTextEq { pattern, value } => format!("any {pattern} == \"{value}\""),
            Self::AllTextEq { pattern, value } => format!("all {pattern} == \"{value}\""),
            Self::ListContains { key, value } | Self::SetContains { key, value } => {
                format!("{key} has \"{value}\"")
            }
            Self::ListSize { key, op, value } | Self::SetSize { key, op, value } => {
                format!("size of {key} {} {value}", op.symbol())
            }
            Self::AnyOf(list) => group(list, " or "),
            Self::AllOf(list) => group(list, " and "),
            Self::Not(one) => format!("not {}", one.describe()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is(key: &str) -> Criterion {
        Criterion::BoolIs {
            key: key.into(),
            expected: true,
        }
    }

    #[test]
    fn any_of_all_of_and_not_combine() {
        let mut facts = Facts::default();
        facts.set_bool("a", true);
        let either = Criterion::AnyOf(vec![is("a"), is("b")]);
        let both = Criterion::AllOf(vec![is("a"), is("b")]);
        assert!(either.evaluate(&facts));
        assert!(!both.evaluate(&facts));
        assert!(Criterion::Not(Box::new(both.clone())).evaluate(&facts));
        assert!(!Criterion::AnyOf(Vec::new()).evaluate(&facts), "none = never");
        assert!(Criterion::AllOf(Vec::new()).evaluate(&facts), "none = always");
        assert_eq!(
            Criterion::Not(Box::new(either)).describe(),
            "not (a is true or b is true)"
        );
        assert_eq!(both.inner().len(), 2);
    }

    #[test]
    fn nested_criteria_read_from_ron() {
        let c: Criterion = ron::from_str(
            r#"AnyOf([BoolIs(key: "a", expected: true), Not(IntCmp(key: "n", op: Ge, value: 2))])"#,
        )
        .unwrap();
        assert!(c.evaluate(&Facts::default()), "n is 0, so not n >= 2");
    }
}
