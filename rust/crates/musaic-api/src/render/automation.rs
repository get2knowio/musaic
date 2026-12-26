//! The bodies of the automation rule's routes (spec 020).

use musaic_app::ops::automation::{
    LapsedReason, Preview, Rule, RuleStatus, Status, UnavailableReason,
};
use serde_json::{Value, json};

fn rule(r: &Rule) -> Value {
    json!({"id": r.id, "version": r.version, "name": r.name})
}

fn lapsed(reason: LapsedReason) -> &'static str {
    match reason {
        LapsedReason::Restored => "restored",
        LapsedReason::LibraryChanged => "library_changed",
        LapsedReason::ModeChanged => "mode_changed",
        LapsedReason::RuleChanged => "rule_changed",
    }
}

pub fn status(s: &Status) -> Value {
    let code = match s.status {
        RuleStatus::Off => "off",
        RuleStatus::Unavailable(_) => "unavailable",
        RuleStatus::NotActivated => "not_activated",
        RuleStatus::Active => "active",
        RuleStatus::Paused => "paused",
        RuleStatus::Lapsed(_) => "lapsed",
        RuleStatus::Unreadable => "unreadable",
    };
    let mut out = json!({
        "mode": s.mode.code(),
        "rule": rule(&s.rule),
        "status": code,
        "researchAfterScan": s.research_after_scan,
    });
    match s.status {
        RuleStatus::Lapsed(reason) => out["lapsedReason"] = json!(lapsed(reason)),
        RuleStatus::Unavailable(UnavailableReason::IdentityUnclear) => {
            out["unavailableReason"] = json!("identity_unclear");
        }
        _ => {}
    }
    if let Some(at) = &s.activated_at {
        out["activatedAt"] = json!(at);
    }
    out
}

pub fn preview(p: &Preview) -> Value {
    json!({
        "rule": rule(&p.rule),
        "digest": p.digest,
        "eligible": p.eligible,
        "excluded": {
            "confirmed": p.excluded.confirmed,
            "rejected": p.excluded.rejected,
            "priorDecision": p.excluded.prior_decision,
            "openRequest": p.excluded.open_request,
            "missing": p.excluded.missing,
            "held": p.excluded.held,
        },
        "timing": p.timing,
        "effects": p.effects,
        "never": p.never,
        "lookups": p.lookups,
        "stops": p.stops,
    })
}
