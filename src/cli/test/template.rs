use crate::cli::template::Template;

/// the pattern of `lines`, which are all of one kind
fn pattern(lines: &[&str]) -> String {
    let mut templates = lines.iter().map(|line| Template::read(line, &[]));
    let mut first = templates.next().unwrap();
    for template in templates {
        assert_eq!(template.kind(), first.kind());
        first.learn(template);
    }
    first.pattern()
}

#[test]
fn a_pattern_keeps_what_its_lines_share() {
    let patterns: [(&[&str], &str); 13] = [
        (&["started in 12ms"], "started in 12ms"),
        (
            &["started in 12ms", "started in 9ms"],
            "started in {12ms|9ms}",
        ),
        (
            &["job 1 done.", "job 2 done.", "job 3 done.", "job 4 done."],
            "job <*> done.",
        ),
        // punctuation that ends a word is no part of it
        (
            &["10.0.0.1: gone at 14:02.", "10.0.0.2: gone at 14:05."],
            "{10.0.0.1|10.0.0.2}: gone at {14:02|14:05}.",
        ),
        (
            &["from mail[10.0.0.1]:25", "from mail[10.0.0.2]:25"],
            "from mail[{10.0.0.1|10.0.0.2}]:25",
        ),
        (
            &["GET /a/1?x=y&z=2 200", "GET /a/2?x=n&z=3 200"],
            "GET {/a/1?x|/a/2?x}={n&z|y&z}={2|3} 200",
        ),
        // a value differs whether or not it has a digit
        (
            &["state=up user=ana", "state=down user=ana"],
            "state={down|up} user=ana",
        ),
        (
            &[r#"no group "a b" here"#, r#"no group "c" here"#],
            r#"no group "{a b|c}" here"#,
        ),
        (
            &[r#"said "a \" b", twice"#, r#"said "c", twice"#],
            r#"said "{a \" b|c}", twice"#,
        ),
        // an apostrophe quotes nothing, and neither does a quote left open
        (&["can't open 'x'", "can't open 'y'"], "can't open '{x|y}'"),
        (&["it's 5\" wide", "it's 6\" wide"], "it's {5|6}\" wide"),
        (
            &["<bdaeaf>; got it", "<b1ae0f>; got it"],
            "<{b1ae0f|bdaeaf}>; got it",
        ),
        // two long values are no easier to read than what they have in common
        (
            &[
                "read /nix/store/00000000000000000000000000000000-a",
                "read /nix/store/11111111111111111111111111111111-a",
            ],
            "read <*>",
        ),
    ];
    for (lines, expected) in patterns {
        assert_eq!(pattern(lines), expected);
    }
}

#[test]
fn lines_that_differ_in_words_are_of_two_kinds() {
    let kind = |text| Template::read(text, &[]).kind();
    assert_ne!(kind("connection opened"), kind("connection closed"));
    assert_ne!(kind("took 5 s"), kind("took ages"));
    // a field is told apart by its name, whatever its value
    let field = |name: &str, value: &str| {
        Template::read("done", &[(name.to_owned(), value.to_owned())]).kind()
    };
    assert_eq!(field("job", "a"), field("job", ""));
    assert_ne!(field("job", "a"), field("unit", "a"));
}
