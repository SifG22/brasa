use super::{
    AgentModel, LaunchAgent, LaunchOptions, default_effort, parse_antigravity_models,
    parse_codex_models, parse_grok_models,
};

fn options(model: Option<&str>, effort: Option<&str>, full_access: bool) -> LaunchOptions {
    LaunchOptions {
        model: model.map(str::to_string),
        effort: effort.map(str::to_string),
        full_access,
    }
}

#[test]
fn a_blank_prompt_just_starts_the_agent() {
    assert_eq!(
        LaunchAgent::Claude.command("  ", &LaunchOptions::default(), true),
        "claude"
    );
}

#[test]
fn the_prompt_is_one_quoted_argument() {
    assert_eq!(
        LaunchAgent::Codex.command("add a login page", &LaunchOptions::default(), false),
        "codex 'add a login page'"
    );
}

#[test]
fn antigravity_takes_the_prompt_through_its_interactive_flag() {
    assert_eq!(
        LaunchAgent::Antigravity.command("fix the tests", &LaunchOptions::default(), true),
        "agy -i 'fix the tests'"
    );
}

#[test]
fn single_quotes_are_escaped_for_each_shell() {
    assert_eq!(
        LaunchAgent::Grok.command("it's broken", &LaunchOptions::default(), true),
        "grok 'it''s broken'"
    );
    assert_eq!(
        LaunchAgent::Grok.command("it's broken", &LaunchOptions::default(), false),
        r"grok 'it'\''s broken'"
    );
}

#[test]
fn powershell_quoting_survives_windows_powershell() {
    let quoted = |prompt| LaunchAgent::Claude.command(prompt, &LaunchOptions::default(), true);
    assert_eq!(quoted("the user’s login"), "claude 'the user’’s login'");
    assert_eq!(
        quoted(r#"say "a b" in C:\x\"#),
        r#"claude ' say \"a b\" in C:\x\ '"#
    );
    assert_eq!(quoted(r#"a\"b"#), r#"claude ' a\\\"b'"#);
    assert_eq!(quoted("-c is broken"), "claude ' -c is broken'");
}

#[test]
fn posix_quoting_escapes_backslashes_for_fish() {
    assert_eq!(
        LaunchAgent::Codex.command(r"it's C:\x\", &LaunchOptions::default(), false),
        r"codex 'it'\''s C:'\\'x'\\''"
    );
}

#[test]
fn full_access_adds_each_agent_its_own_flag() {
    let full_access = options(None, None, true);
    assert_eq!(
        LaunchAgent::Claude.command("", &full_access, true),
        "claude --dangerously-skip-permissions"
    );
    assert_eq!(
        LaunchAgent::Codex.command("", &full_access, true),
        "codex --dangerously-bypass-approvals-and-sandbox"
    );
    assert_eq!(
        LaunchAgent::Antigravity.command("go", &full_access, true),
        "agy --dangerously-skip-permissions -i 'go'"
    );
    assert_eq!(
        LaunchAgent::Grok.command("", &full_access, true),
        "grok --always-approve"
    );
}

#[test]
fn model_and_effort_use_each_agent_flags() {
    assert_eq!(
        LaunchAgent::Claude.command("hi", &options(Some("opus"), Some("high"), false), true),
        "claude --model opus --effort high 'hi'"
    );
    assert_eq!(
        LaunchAgent::Codex.command("", &options(Some("gpt-6-luna"), Some("xhigh"), false), true),
        "codex -m gpt-6-luna -c model_reasoning_effort=xhigh"
    );
    assert_eq!(
        LaunchAgent::Antigravity.command(
            "go",
            &options(Some("gemini-4-hydrogen-high"), None, false),
            true
        ),
        "agy --model gemini-4-hydrogen-high -i 'go'"
    );
    assert_eq!(
        LaunchAgent::Grok.command("", &options(Some("grok-4.7"), None, false), true),
        "grok -m grok-4.7"
    );
}

#[test]
fn a_model_that_needs_quoting_is_left_out() {
    assert_eq!(
        LaunchAgent::Claude.command(
            "",
            &options(Some("opus; rm -rf ~"), Some("-x"), false),
            true
        ),
        "claude"
    );
}

#[test]
fn codex_lists_only_its_picker_models_in_priority_order() {
    let cache = r#"{
        "fetched_at": "2026-12-01T10:00:00Z",
        "models": [
            {"slug": "b", "display_name": "B", "visibility": "list", "priority": 3,
             "supported_reasoning_levels": [{"effort": "low"}, {"effort": "high"}]},
            {"slug": "hidden", "display_name": "Hidden", "visibility": "hide", "priority": 1},
            {"slug": "a", "visibility": "list", "priority": 2}
        ]
    }"#;
    assert_eq!(
        parse_codex_models(cache),
        vec![
            AgentModel {
                id: "a".into(),
                name: "a".into(),
                efforts: vec![],
                effort_in_id: false,
            },
            AgentModel {
                id: "b".into(),
                name: "B".into(),
                efforts: vec!["low".into(), "high".into()],
                effort_in_id: false,
            },
        ]
    );
    assert!(parse_codex_models("not json").is_empty());
}

#[test]
fn antigravity_effort_variants_become_one_model_with_efforts() {
    let output = "Fetching available models...
                  gemini-4-hydrogen-high	Gemini 4 Hydrogen (High)
                  gemini-4-hydrogen-xhigh	Gemini 4 Hydrogen (XHigh)
                  gemini-4-hydrogen-low	Gemini 4 Hydrogen (Low)
                  claude-sonnet-5-5	Claude Sonnet 5.5
";
    assert_eq!(
        parse_antigravity_models(output),
        vec![
            AgentModel {
                id: "gemini-4-hydrogen".into(),
                name: "Gemini 4 Hydrogen".into(),
                efforts: vec!["low".into(), "high".into(), "xhigh".into()],
                effort_in_id: true,
            },
            AgentModel {
                id: "claude-sonnet-5-5".into(),
                name: "Claude Sonnet 5.5".into(),
                efforts: vec![],
                effort_in_id: false,
            },
        ]
    );
}

#[test]
fn grok_models_follow_their_heading() {
    let output = "You are not authenticated.\n\nDefault model: grok-4.7\n\n\
                  Available models:\n  * grok-4.7 (default)\n  grok-4.7-mini\n";
    let ids: Vec<String> = parse_grok_models(output)
        .into_iter()
        .map(|model| model.id)
        .collect();
    assert_eq!(ids, vec!["grok-4.7", "grok-4.7-mini"]);
}

#[test]
fn medium_is_the_default_effort_when_there_is_one() {
    let efforts = |list: &[&str]| {
        list.iter()
            .map(|effort| effort.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        default_effort(&efforts(&["low", "medium", "high"])),
        Some("medium".to_string())
    );
    assert_eq!(
        default_effort(&efforts(&["high", "xhigh"])),
        Some("high".to_string())
    );
    assert_eq!(default_effort(&[]), None);
}
