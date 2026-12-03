//! Constant folding of integer expressions (array bounds, string lengths, enum values).

use crate::expr::{BinOp, Expr, ExprKind, Literal, UnOp};
use crate::lexer::parse_int_literal;

/// Maximum recursion depth when constants refer to other constants.
pub const MAX_FOLD_DEPTH: usize = 32;

/// Folds `e` to an integer. `lookup` resolves identifiers and dotted paths
/// (text as written, e.g. `GVL.cMax`) and receives the current depth for cycle protection.
pub fn fold_int(
    e: &Expr,
    depth: usize,
    lookup: &dyn Fn(&str, usize) -> Option<i64>,
) -> Option<i64> {
    if depth > MAX_FOLD_DEPTH {
        return None;
    }
    match &e.kind {
        ExprKind::Literal(Literal::Int(v)) => v.and_then(|v| i64::try_from(v).ok()),
        ExprKind::Literal(Literal::Bool(b)) => Some(i64::from(*b)),
        ExprKind::Literal(Literal::Typed { prefix, value }) => {
            // INT#5, UDINT#16#FF, BOOL#1 …; not T#…
            if crate::types::Elementary::from_name(prefix).is_some_and(|el| el.is_integer_like()) {
                let (neg, v) = match value.strip_prefix('-') {
                    Some(r) => (true, r),
                    None => (false, value.strip_prefix('+').unwrap_or(value)),
                };
                let n = i64::try_from(parse_int_literal(v)?).ok()?;
                Some(if neg { -n } else { n })
            } else {
                None
            }
        }
        ExprKind::Paren(i) => fold_int(i, depth, lookup),
        ExprKind::Unary { op, operand } => {
            let v = fold_int(operand, depth, lookup)?;
            match op {
                UnOp::Neg => v.checked_neg(),
                UnOp::Plus => Some(v),
                UnOp::Not => Some(!v),
            }
        }
        ExprKind::Binary { op, lhs, rhs } => {
            let a = fold_int(lhs, depth, lookup)?;
            let b = fold_int(rhs, depth, lookup)?;
            match op {
                BinOp::Add => a.checked_add(b),
                BinOp::Sub => a.checked_sub(b),
                BinOp::Mul => a.checked_mul(b),
                BinOp::Div => a.checked_div(b),
                BinOp::Mod => a.checked_rem(b),
                BinOp::Pow => u32::try_from(b).ok().and_then(|b| a.checked_pow(b)),
                BinOp::And | BinOp::AndThen => Some(a & b),
                BinOp::Or | BinOp::OrElse => Some(a | b),
                BinOp::Xor => Some(a ^ b),
                _ => None,
            }
        }
        ExprKind::Ident(_) | ExprKind::Member { .. } => {
            let path = path_text(e)?;
            lookup(&path, depth + 1)
        }
        ExprKind::Call { callee, args } => {
            // MIN/MAX/SIZEOF-free subset: MIN, MAX of constants
            let name = path_text(callee)?.to_ascii_uppercase();
            let vals: Option<Vec<i64>> = args
                .iter()
                .map(|a| fold_int(&a.value, depth, lookup))
                .collect();
            let vals = vals?;
            match name.as_str() {
                "MIN" => vals.into_iter().min(),
                "MAX" => vals.into_iter().max(),
                "ABS" if vals.len() == 1 => vals[0].checked_abs(),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Dotted text of an identifier/member chain, `None` for anything else.
pub fn path_text(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Ident(n) => Some(n.text.clone()),
        ExprKind::Member { base, member } => Some(format!("{}.{}", path_text(base)?, member.text)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::parse_expression;

    fn f(s: &str) -> Option<i64> {
        let e = parse_expression(s).expr;
        fold_int(&e, 0, &|p, d| match p.to_ascii_lowercase().as_str() {
            "gvl.cmax" => Some(10),
            "loop" => fold_int(&parse_expression("loop + 1").expr, d, &|_, _| None),
            _ => None,
        })
    }

    #[test]
    fn folds() {
        assert_eq!(f("0"), Some(0));
        assert_eq!(f("GVL.cMax - 1"), Some(9));
        assert_eq!(f("(GVL.cMax + 2) * 3 MOD 7"), Some(1));
        assert_eq!(f("16#10 + INT#-2"), Some(14));
        assert_eq!(f("MAX(1, GVL.cMax)"), Some(10));
        assert_eq!(f("unknown"), None);
        assert_eq!(f("T#5s"), None);
        assert_eq!(f("5 / 0"), None);
    }
}
