//! The bodies of the cover rule's routes (spec 021).

use musaic_app::ops::cover_rule::{Preview, Rule, RuleState, Status};
use serde_json::{Value, json};

fn rule(r: &Rule) -> Value {
    json!({"id": r.id, "version": r.version, "name": r.name, "digest": r.digest})
}

pub fn status(s: &Status) -> Value {
    let state = match s.state {
        RuleState::Off => "off",
        RuleState::Active => "active",
        RuleState::Paused => "paused",
        RuleState::Lapsed => "lapsed",
        RuleState::Unavailable => "unavailable",
        RuleState::Unreadable => "unreadable",
    };
    let mut out = json!({
        "state": state,
        "mode": s.mode.code(),
        "rule": rule(&s.rule),
        "recovery": {"bytes": s.recovery.bytes, "runs": s.recovery.runs},
        "lists": s.lists,
    });
    if let Some(reason) = s.reason {
        out["reason"] = json!(reason);
    }
    if let Some(at) = &s.activated_at {
        out["activatedAt"] = json!(at);
    }
    out
}

pub fn preview(p: &Preview) -> Value {
    let reasons: Vec<Value> = p
        .reasons
        .iter()
        .map(|(code, text)| json!({"code": code, "text": text}))
        .collect();
    json!({
        "rule": rule(&p.rule),
        "digest": p.digest,
        "eligibility": p.eligibility,
        "evidence": p.evidence,
        "effects": p.effects,
        "recovery": p.recovery,
        "timing": p.timing,
        "never": p.never,
        "limits": p.limits,
        "stops": p.stops,
        "reasons": reasons,
        "recoveryLocation": p.recovery_location,
    })
}
