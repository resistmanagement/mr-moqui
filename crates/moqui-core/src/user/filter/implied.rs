/*
 * This software is in the public domain under CC0 1.0 Universal plus a
 * Grant of Patent License.
 *
 * To the extent possible under law, the author(s) have dedicated all
 * copyright and related and neighboring rights to this software to the
 * public domain worldwide. This software is distributed without any
 * warranty.
 *
 * You should have received a copy of the CC0 Public Domain Dedication
 * along with this software (see the LICENSE.md file). If not, see
 * <http://creativecommons.org/publicdomain/zero/1.0/>.
 */

//! Parts of a rule that another part already decides. Two filters often hold an entity's rows to the same organization, one
//! plainly and one as the first of several ways to be admitted, each of them a subquery for every row. Where the plain part
//! holds, the wider one always does, so it is left out: `a = 1 AND (a IN (1, 2) OR b)` is `a = 1`.

use moqui_db::sql::{Condition, FieldRef};
use moqui_lib::object::Value;

/// The most texts looked up in another part's: a user is of a few organizations, and a filter that lists records by id may
/// ask for thousands.
const MAX_TEXTS: usize = 50;

/// `parts`, all of which are asked for, without those that hold for every row another part admits. Only a comparison of a
/// field with one or several texts decides another part, so what is left admits exactly the same rows.
pub(super) fn without_implied(mut parts: Vec<Condition>) -> Vec<Condition> {
    let mut at = 0;
    while at < parts.len() {
        let implied = matches!(parts[at], Condition::Or(_) | Condition::And(_))
            && parts
                .iter()
                .enumerate()
                .any(|(other, part)| other != at && admitted(part).is_some_and(|held| implies(&held, &parts[at])));
        if implied {
            parts.remove(at);
        } else {
            at += 1;
        }
    }
    parts
}

/// The field a comparison is of and the texts it admits: none for any other condition, for no text at all or a long list, and
/// for a value that is not text, which a database may compare in ways of its own.
fn admitted(condition: &Condition) -> Option<(&FieldRef, Vec<&str>)> {
    let (field, values) = match condition {
        Condition::Equals(field, value) => (field, std::slice::from_ref(value)),
        Condition::In(field, values) => (field, values.as_slice()),
        _ => return None,
    };
    if values.len() > MAX_TEXTS {
        return None;
    }
    let texts = values.iter().map(Value::as_str).collect::<Option<Vec<_>>>()?;
    (!texts.is_empty()).then_some((field, texts))
}

/// Every row that `held` admits meets `condition`. `false` when that is not plain to see.
fn implies(held: &(&FieldRef, Vec<&str>), condition: &Condition) -> bool {
    match condition {
        Condition::Or(parts) => parts.iter().any(|part| implies(held, part)),
        Condition::And(parts) => !parts.is_empty() && parts.iter().all(|part| implies(held, part)),
        // one value that is not text does not take away what the others admit
        Condition::In(field, values) => {
            field == held.0
                && held
                    .1
                    .iter()
                    .all(|text| values.iter().any(|value| value.as_str() == Some(*text)))
        }
        Condition::Equals(field, value) => field == held.0 && held.1.iter().all(|text| value.as_str() == Some(*text)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(values: &[&str]) -> Vec<Value> {
        values.iter().map(|value| Value::string(*value)).collect()
    }

    fn org(value: &str) -> Condition {
        Condition::equals("organizationPartyId", Value::string(value))
    }

    fn orgs(values: &[&str]) -> Condition {
        Condition::is_in("organizationPartyId", texts(values))
    }

    fn wide(values: &[&str]) -> Condition {
        let mine = Condition::equals("ownerPartyId", Value::string("ME"));
        Condition::or(vec![mine.clone(), Condition::or(vec![orgs(values), mine])])
    }

    fn left(parts: Vec<Condition>) -> String {
        format!("{:?}", without_implied(parts))
    }

    #[test]
    fn a_part_the_plain_one_decides_is_left_out_in_either_order() {
        assert_eq!(left(vec![org("A"), wide(&["A", "B"])]), format!("{:?}", vec![org("A")]));
        assert_eq!(left(vec![wide(&["A"]), org("A")]), format!("{:?}", vec![org("A")]));
        assert_eq!(
            left(vec![orgs(&["A", "B"]), wide(&["B", "A"])]),
            format!("{:?}", vec![orgs(&["A", "B"])])
        );
    }

    #[test]
    fn a_part_that_may_refuse_a_row_stays() {
        let mine = Condition::equals("ownerPartyId", Value::string("ME"));
        let elsewhere = Condition::equals(FieldRef::aliased("wep", "organizationPartyId"), Value::string("A"));
        for parts in [
            vec![org("C"), wide(&["A", "B"])],
            vec![orgs(&["A", "C"]), wide(&["A", "B"])],
            vec![orgs(&[]), wide(&["A"])],
            vec![org("A"), wide(&[])],
            vec![elsewhere, wide(&["A"])],
            vec![org("A"), Condition::and(vec![orgs(&["A"]), mine.clone()])],
            vec![org("A"), Condition::and(Vec::new())],
            vec![
                org("A"),
                Condition::or(vec![mine.clone(), Condition::negate(orgs(&["A"]))]),
            ],
            vec![Condition::or(vec![org("A"), mine]), wide(&["A"])],
            vec![Condition::equals("organizationPartyId", Value::Null), wide(&["A"])],
            vec![wide(&["A"]), wide(&["A"])],
            vec![orgs(&["A"; MAX_TEXTS + 1]), wide(&["A"])],
        ] {
            assert_eq!(left(parts.clone()), format!("{parts:?}"));
        }
    }
}
