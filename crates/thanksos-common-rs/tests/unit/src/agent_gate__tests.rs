// Tests moved from src/agent_gate.rs (module `tests`). Compiled only in test builds.
use super::*;

// The only place the real prefixes appear: proves the stored hashes match them.
#[test]
fn stored_hashes_match_the_prefixes() {
    assert_eq!(AGENT_PREFIXES[0], (6, fnv1a64(b"CLAUDE")));
    assert_eq!(AGENT_PREFIXES[1], (12, fnv1a64(b"ANTIGRAVITY_")));
    assert_eq!(AGENT_PREFIXES[2], (4, fnv1a64(b"AGY_")));
    assert_eq!(SECRET_PREFIXES[3], (10, fnv1a64(b"ANTHROPIC_")));
    assert_eq!(SECRET_PREFIXES[4], (10, fnv1a64(b"GEMINI_CLI")));
    assert_eq!(SECRET_PREFIXES[5], (13, fnv1a64(b"CODEX_SANDBOX")));
    assert_eq!(SECRET_PREFIXES[6], (7, fnv1a64(b"OPENAI_")));
    for (i, p) in AGENT_PREFIXES.iter().enumerate() {
        assert_eq!(SECRET_PREFIXES[i], *p);
    }
    assert_eq!(FAMILY_PREFIXES[0], (11, fnv1a64(b"ANTIGRAVITY")));
    assert_eq!(FAMILY_PREFIXES[1], (3, fnv1a64(b"AGY")));
    assert_eq!(FAMILY_PREFIXES[2], (5, fnv1a64(b"CODEX")));
}

#[test]
fn family_prefixes_cover_the_tool_families() {
    assert!(is_family_env_key(b"ANTIGRAVITY"));
    assert!(is_family_env_key(b"ANTIGRAVITY_AGENT"));
    assert!(is_family_env_key(b"AGY"));
    assert!(is_family_env_key(b"AGY_SESSION"));
    assert!(is_family_env_key(b"CODEX"));
    assert!(is_family_env_key(b"CODEX_HOME"));
    assert!(is_family_env_key(b"CODEX_SANDBOX_NETWORK_DISABLED"));
    assert!(!is_family_env_key(b"CLAUDECODE"));
    assert!(!is_family_env_key(b"ANTIGRAVIT"));
    assert!(!is_family_env_key(b"AG"));
    assert!(!is_family_env_key(b"CODE"));
    assert!(!is_family_env_key(b"XCODEX"));
    assert!(!is_family_env_key(b"codex"));
    assert!(!is_family_env_key(b""));
}

#[test]
fn fnv_reference_vectors() {
    assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
}

#[test]
fn prefix_matching() {
    assert!(is_agent_env_key(b"CLAUDECODE"));
    assert!(is_agent_env_key(b"CLAUDE_CODE_ENTRYPOINT"));
    assert!(is_agent_env_key(b"CLAUDE"));
    assert!(is_agent_env_key(b"ANTIGRAVITY_AGENT"));
    assert!(is_agent_env_key(b"AGY_SESSION"));
    assert!(!is_agent_env_key(b"CLAUD"));
    assert!(!is_agent_env_key(b"XCLAUDE"));
    assert!(!is_agent_env_key(b"claudecode"));
    assert!(!is_agent_env_key(b"ANTIGRAVITY"));
    assert!(!is_agent_env_key(b"AGY"));
    assert!(!is_agent_env_key(b"ANTHROPIC_API_KEY"));
    assert!(!is_agent_env_key(b"HOME"));
    assert!(!is_agent_env_key(b""));
    assert!(is_secret_env_key(b"ANTHROPIC_API_KEY"));
    assert!(is_secret_env_key(b"OPENAI_API_KEY"));
    assert!(is_secret_env_key(b"GEMINI_CLI_IDE"));
    assert!(is_secret_env_key(b"CODEX_SANDBOX_NETWORK_DISABLED"));
    assert!(is_secret_env_key(b"CLAUDECODE"));
    assert!(!is_secret_env_key(b"GEMINI"));
    assert!(!is_secret_env_key(b"PATH"));
}

#[test]
fn pairs_and_blobs() {
    assert!(is_agent_env_pair(b"CLAUDECODE", b"1"));
    assert!(!is_agent_env_pair(b"CLAUDECODE", b""));
    assert!(is_agent_env_pair(b"THANKSOS_AGENT_READONLY", b"1"));
    assert!(!is_agent_env_pair(b"THANKSOS_AGENT_READONLY", b"0"));
    assert!(!is_agent_env_pair(b"THANKSOS_AGENT_READONLY", b""));
    assert!(is_agent_env_pair(b"THANKSOS_AUTOMATION", b"yes"));
    assert!(!is_agent_env_pair(b"THANKSOS_AUTOMATION", b"0"));
    assert!(environ_blob_is_agent(b"HOME=/tmp\0CLAUDECODE=1\0"));
    assert!(environ_blob_is_agent(b"HOME=/tmp\0THANKSOS_AGENT_READONLY=1"));
    assert!(!environ_blob_is_agent(b"HOME=/tmp\0CLAUDECODE=\0PATH=/bin\0"));
    assert!(!environ_blob_is_agent(b""));
    assert!(!environ_blob_is_agent(b"NOEQUALS\0"));
    let extra = vec!["MYBOT_".to_string(), String::new()];
    assert!(environ_blob_is_agent_with(b"MYBOT_X=1\0", &extra));
    assert!(!environ_blob_is_agent_with(b"OTHER=1\0", &extra));
    assert!(vars_are_agent([("AGY_X", "1")]));
    assert!(!vars_are_agent([("PATH", "/bin")]));
}
