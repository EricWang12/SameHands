//! The sandbox interlock. The driver hooks the keyboard, injects input, and starts and kills the
//! elevated daemon — safe only inside Windows Sandbox, whose logon account is `WDAGUtilityAccount`.
//! [`decide`] is the whole rule and takes no override: both the account and an explicit opt-in
//! environment variable must be present.

/// The fixed account name of the Windows Sandbox session.
pub const SANDBOX_USER: &str = "WDAGUtilityAccount";

/// The environment variable the sandbox launch script sets to `1` for the driver only.
pub const SANDBOX_ENV: &str = "SAMEHANDS_E2E_SANDBOX";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    Allow,
    Refuse,
}

/// The entire interlock rule: allow only when the user is the sandbox account **and** the opt-in
/// variable is exactly `"1"`. There is deliberately no override flag.
pub fn decide(username: &str, sandbox_flag: Option<&str>) -> Gate {
    if username == SANDBOX_USER && sandbox_flag == Some("1") { Gate::Allow } else { Gate::Refuse }
}

/// Evaluate [`decide`] against the current environment.
pub fn check_env() -> Gate {
    let user = std::env::var("USERNAME").unwrap_or_default();
    let flag = std::env::var(SANDBOX_ENV).ok();
    decide(&user, flag.as_deref())
}

/// A one-line reason to print when refusing.
pub fn refusal_message() -> String {
    format!(
        "samehands-e2e runs only inside Windows Sandbox: it requires USERNAME={SANDBOX_USER} and the \
         environment variable {SANDBOX_ENV}=1. Refusing (exit 2)."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_only_the_sandbox_account_with_the_flag() {
        assert_eq!(decide(SANDBOX_USER, Some("1")), Gate::Allow);
    }

    #[test]
    fn refuses_without_the_flag() {
        assert_eq!(decide(SANDBOX_USER, None), Gate::Refuse);
        assert_eq!(decide(SANDBOX_USER, Some("0")), Gate::Refuse);
        assert_eq!(decide(SANDBOX_USER, Some("")), Gate::Refuse);
        assert_eq!(decide(SANDBOX_USER, Some("true")), Gate::Refuse);
        assert_eq!(decide(SANDBOX_USER, Some("1 ")), Gate::Refuse, "no trimming: exact match only");
    }

    #[test]
    fn refuses_any_other_account_even_with_the_flag() {
        for user in ["alex", "Administrator", "SYSTEM", "wdagutilityaccount", ""] {
            assert_eq!(decide(user, Some("1")), Gate::Refuse, "{user}");
        }
    }

    #[test]
    fn refuses_when_nothing_is_set() {
        assert_eq!(decide("", None), Gate::Refuse);
    }
}
