//! The sandbox interlock. The driver hooks the keyboard, injects input, and starts and kills the
//! elevated daemon — safe only on a machine that is thrown away: Windows Sandbox, whose logon account
//! is `WDAGUtilityAccount`, or a computer that GitHub Actions made for one job. [`decide`] is the whole
//! rule and takes no override: both the machine and an explicit opt-in environment variable must fit.

/// The fixed account name of the Windows Sandbox session.
pub const SANDBOX_USER: &str = "WDAGUtilityAccount";

/// The environment variable the sandbox launch script sets to `1` for the driver only.
pub const SANDBOX_ENV: &str = "SAMEHANDS_E2E_SANDBOX";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    Allow,
    Refuse,
}

/// A computer of GitHub Actions: its account, and what the two variables say that GitHub sets there.
/// `RUNNER_ENVIRONMENT` tells the computers made for one job from those that somebody lends to GitHub.
pub const RUNNER_USER: &str = "runneradmin";
pub const RUNNER_ENV: [(&str, &str); 2] =
    [("GITHUB_ACTIONS", "true"), ("RUNNER_ENVIRONMENT", "github-hosted")];

/// The entire interlock rule: allow only on a machine that is thrown away (the sandbox account, or a
/// computer of GitHub Actions) **and** when the opt-in variable is exactly `"1"`. There is
/// deliberately no override flag.
pub fn decide(username: &str, github_hosted: bool, sandbox_flag: Option<&str>) -> Gate {
    let thrown_away = username == SANDBOX_USER || (username == RUNNER_USER && github_hosted);
    if thrown_away && sandbox_flag == Some("1") { Gate::Allow } else { Gate::Refuse }
}

/// Evaluate [`decide`] against the current environment.
pub fn check_env() -> Gate {
    let user = std::env::var("USERNAME").unwrap_or_default();
    let flag = std::env::var(SANDBOX_ENV).ok();
    let github_hosted = RUNNER_ENV.iter().all(|(name, value)| std::env::var(name).as_deref() == Ok(value));
    decide(&user, github_hosted, flag.as_deref())
}

/// A one-line reason to print when refusing.
pub fn refusal_message() -> String {
    format!(
        "samehands-e2e runs only inside Windows Sandbox (USERNAME={SANDBOX_USER}) or on a computer of \
         GitHub Actions, with the environment variable {SANDBOX_ENV}=1. Refusing (exit 2)."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_only_the_machines_that_are_thrown_away_with_the_flag() {
        assert_eq!(decide(SANDBOX_USER, false, Some("1")), Gate::Allow);
        assert_eq!(decide(RUNNER_USER, true, Some("1")), Gate::Allow);
    }

    #[test]
    fn a_name_alone_is_not_a_computer_of_github() {
        assert_eq!(decide(RUNNER_USER, false, Some("1")), Gate::Refuse);
        assert_eq!(decide("alex", true, Some("1")), Gate::Refuse, "a computer lent to GitHub");
        assert_eq!(decide(RUNNER_USER, true, None), Gate::Refuse);
    }

    #[test]
    fn refuses_without_the_flag() {
        assert_eq!(decide(SANDBOX_USER, false, None), Gate::Refuse);
        assert_eq!(decide(SANDBOX_USER, false, Some("0")), Gate::Refuse);
        assert_eq!(decide(SANDBOX_USER, false, Some("")), Gate::Refuse);
        assert_eq!(decide(SANDBOX_USER, false, Some("true")), Gate::Refuse);
        assert_eq!(decide(SANDBOX_USER, false, Some("1 ")), Gate::Refuse, "no trimming: exact match only");
    }

    #[test]
    fn refuses_any_other_account_even_with_the_flag() {
        for user in ["alex", "Administrator", "SYSTEM", "wdagutilityaccount", ""] {
            assert_eq!(decide(user, false, Some("1")), Gate::Refuse, "{user}");
        }
    }

    #[test]
    fn refuses_when_nothing_is_set() {
        assert_eq!(decide("", false, None), Gate::Refuse);
    }
}
