use super::*;
use std::path::Path;

#[test]
fn a_small_file_is_sent_whole() {
    let text = "fn a() {\n    x\n}";
    assert_eq!(window(text, 13), (0..13, 13..text.len()));
    assert_eq!(window("", 0), (0..0, 0..0));
    // A caret past the end, from an older text, stays in it.
    assert_eq!(window("ab", 9), (0..2, 2..2));
}

#[test]
fn the_text_around_the_caret_is_cut_on_line_boundaries() {
    // Lines of 11 bytes: ten digits and a line break.
    let text = "0123456789\n".repeat(1000);
    // 6000 bytes before the caret fall inside line 354: the window starts with line 355.
    let (prefix, suffix) = window(&text, 9900);
    assert_eq!(prefix, 3905..9900);
    assert_eq!(prefix.start % 11, 0);
    assert!(prefix.len() <= PREFIX_MAX);
    assert_eq!(suffix, 9900..text.len());
    // Right on the start of a line: that line is kept.
    assert_eq!(window(&text, 9905).0, 3905..9905);
    // After the caret: up to the end of the last whole line within 2000 bytes.
    let (_, suffix) = window(&text, 11);
    assert_eq!(suffix, 11..2001);
    assert_eq!(text.as_bytes()[suffix.end], b'\n');
    assert!(suffix.len() <= SUFFIX_MAX);
}

#[test]
fn a_line_longer_than_the_limits_is_cut_inside() {
    let text = "x".repeat(10_000);
    assert_eq!(window(&text, 9000), (3000..9000, 9000..10_000));
    assert_eq!(window(&text, 1000), (0..1000, 1000..3000));
    // On character boundaries.
    let text = "é".repeat(5000);
    let (prefix, suffix) = window(&text, 9001);
    for at in [prefix.start, prefix.end, suffix.start, suffix.end] {
        assert!(text.is_char_boundary(at), "{at}");
    }
    assert_eq!(prefix.end, 9000);
}

#[test]
fn the_caret_fits_at_the_end_of_a_line_or_before_closing_signs() {
    for after in ["", "   ", ")", "  )]; ", "\")", "}", "',"] {
        assert!(caret_fits(after), "{after:?}");
    }
    for after in ["x)", " foo", "+ 1", "a"] {
        assert!(!caret_fits(after), "{after:?}");
    }
}

#[test]
fn secret_files_are_never_sent() {
    for name in [
        ".env",
        ".env.local",
        "config/.ENV.production",
        "server.pem",
        "tls.key",
        "id_rsa",
        "home/.ssh/id_rsa.pub",
        "id_ed25519",
        "my_secrets.yaml",
        "aws-credentials.json",
        "Credentials.toml",
    ] {
        assert!(excluded(Path::new(name)), "{name}");
    }
    for name in [
        "main.rs",
        "environment.ts",
        "keyboard.rs",
        "monkey.py",
        "src/env.rs",
    ] {
        assert!(!excluded(Path::new(name)), "{name}");
    }
}

#[test]
fn a_suggestion_is_asked_for_only_where_it_fits() {
    let path = Path::new("src/main.rs");
    let base = Trigger {
        enabled: true,
        focused: true,
        read_only: false,
        selection: false,
        carets: 1,
        popup: false,
        after: "",
        path: Some(path),
    };
    assert!(may_trigger(&base));
    assert!(may_trigger(&Trigger { path: None, ..base }));
    assert!(may_trigger(&Trigger { after: ")", ..base }));
    let secret = Path::new(".env");
    for no in [
        Trigger {
            enabled: false,
            ..base
        },
        Trigger {
            focused: false,
            ..base
        },
        Trigger {
            read_only: true,
            ..base
        },
        Trigger {
            selection: true,
            ..base
        },
        Trigger { carets: 2, ..base },
        Trigger {
            popup: true,
            ..base
        },
        Trigger {
            after: "foo)",
            ..base
        },
        Trigger {
            path: Some(secret),
            ..base
        },
    ] {
        assert!(!may_trigger(&no), "{no:?}");
    }
}
