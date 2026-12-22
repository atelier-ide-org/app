use super::*;

const TS: StubStyle = StubStyle {
    typed: true,
    override_keyword: false,
};
const JS: StubStyle = StubStyle {
    typed: false,
    override_keyword: false,
};

fn member_of(text: &str, class: &str, name: &str) -> Member {
    let class = find_class(text, class).unwrap();
    members(text, &class)
        .into_iter()
        .find(|m| display_name(m) == name)
        .unwrap()
}

fn names(list: &[Member]) -> Vec<String> {
    list.iter().map(display_name).collect()
}

#[test]
fn the_classes_of_a_text_have_their_name_base_and_body() {
    let text = "class A {}\nexport default class B extends ns.A<T> implements I<{ x: 1 }> {\n  m() {}\n}\nconst C = class extends mixin(A) {};\n";
    let found = classes(text);
    assert_eq!(found.len(), 3);
    assert_eq!(found[0].name.as_deref(), Some("A"));
    assert_eq!(found[0].base, None);
    assert_eq!(&text[found[0].open..=found[0].close], "{}");
    assert_eq!(found[1].name.as_deref(), Some("B"));
    let (base, at) = found[1].base.clone().unwrap();
    assert_eq!(base, "A");
    assert_eq!(&text[at..at + 1], "A");
    assert!(text[found[1].open..=found[1].close].starts_with("{\n  m() {}"));
    assert_eq!(found[1].start, text.find("class B").unwrap());
    // A class expression has no name; a call is not a base the IDE follows.
    assert_eq!(found[2].name, None);
    assert_eq!(found[2].base, None);
}

#[test]
fn class_in_strings_comments_and_properties_is_not_a_class() {
    let text = "const s = 'class X {}'; // class Y {}\n/* class Z {} */ a.class; <div class=\"c\" />; `class ${'W'} {}`;\nclass Real {}";
    let found = classes(text);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name.as_deref(), Some("Real"));
}

#[test]
fn class_at_is_the_innermost_class_and_find_class_goes_by_name() {
    let text = "class Outer extends Base {\n  m() {\n    return class Inner extends Other { x() {} };\n  }\n}\n";
    let inner = text.find("x()").unwrap();
    assert_eq!(
        class_at(text, inner).unwrap().name.as_deref(),
        Some("Inner")
    );
    let outer = text.find("m()").unwrap();
    assert_eq!(
        class_at(text, outer).unwrap().name.as_deref(),
        Some("Outer")
    );
    // The header of the class counts.
    assert_eq!(class_at(text, 3).unwrap().name.as_deref(), Some("Outer"));
    assert_eq!(class_at("let x = 1;", 3), None);
    assert_eq!(find_class(text, "Inner").unwrap().base.unwrap().0, "Other");
    assert_eq!(find_class(text, "Nope"), None);
}

#[test]
fn members_read_methods_accessors_fields_and_their_modifiers() {
    let text = r#"abstract class Base<T> {
  static count = 0;
  #secret = 1;
  private hidden(): void {}
  protected name: string = "x";
  handler = () => { return 1; };
  constructor(private readonly id: number) { super(); }
  static { init(); }
  @log() async load<K extends keyof T>(key: K, opts?: { deep: boolean }): Promise<T[K]> { return null!; }
  get size(): number { return 0; }
  set size(value: number) {}
  abstract render(): void
  protected *items(...rest: string[]): Iterable<string> {}
  'quoted-name'(a = 1) {}
  [Symbol.iterator]() {}
  optional?(): string;
}
"#;
    let class = find_class(text, "Base").unwrap();
    let list = members(text, &class);
    assert_eq!(
        names(&list),
        [
            "count",
            "#secret",
            "hidden",
            "name",
            "handler",
            "constructor",
            "load",
            "get size",
            "set size",
            "render",
            "items",
            "'quoted-name'",
            "[Symbol.iterator]",
            "optional",
        ]
    );
    assert!(list[0].is_static && list[0].kind == MemberKind::Field);
    assert!(list[1].is_private);
    assert!(list[2].is_private && list[2].kind == MemberKind::Method);
    assert_eq!(list[3].access.as_deref(), Some("protected"));
    assert_eq!(list[4].kind, MemberKind::Field);
    let load = &list[6];
    assert!(load.is_async);
    assert_eq!(load.type_params.as_deref(), Some("<K extends keyof T>"));
    assert_eq!(load.ret.as_deref(), Some("Promise<T[K]>"));
    assert_eq!(load.params.len(), 2);
    assert_eq!(load.params[1].ty.as_deref(), Some("{ deep: boolean }"));
    assert!(load.params[1].optional);
    assert!(text[load.span.clone()].starts_with("@log() async load"));
    assert!(text[load.span.clone()].ends_with("return null!; }"));
    assert_eq!(list[7].kind, MemberKind::Getter);
    assert_eq!(list[8].kind, MemberKind::Setter);
    assert!(list[9].is_abstract);
    assert_eq!(list[9].ret.as_deref(), Some("void"));
    assert!(list[10].generator);
    assert!(list[10].params[0].rest);
    assert!(list[11].params[0].default);
    assert!(list[12].computed);
    assert_eq!(list[13].ret.as_deref(), Some("string"));
}

#[test]
fn decorators_without_arguments_do_not_eat_the_name() {
    let text = "class A {\n  @Input name: string;\n  @HostListener.on('click', ['$event']) @a.b onClick(@Inject(X) e: Event) {}\n}";
    let a = find_class(text, "A").unwrap();
    let list = members(text, &a);
    assert_eq!(names(&list), ["name", "onClick"]);
    assert_eq!(list[1].params[0].name.as_deref(), Some("e"));
    assert_eq!(list[1].params[0].ty.as_deref(), Some("Event"));
}

#[test]
fn members_of_a_declaration_file_end_with_semicolons() {
    let text = "export declare class Component<P> {\n    setState(state: Partial<P>, callback?: () => void): void;\n    render(): ReactNode;\n    get props(): P;\n}\n";
    let class = find_class(text, "Component").unwrap();
    let list = members(text, &class);
    assert_eq!(names(&list), ["setState", "render", "get props"]);
    assert_eq!(list[0].params[1].ty.as_deref(), Some("() => void"));
    assert_eq!(list[0].ret.as_deref(), Some("void"));
    assert_eq!(list[1].ret.as_deref(), Some("ReactNode"));
}

#[test]
fn return_types_with_object_literals_and_unions_stop_at_the_body() {
    let text = "class A {\n  f(): { a: number } | null { return null; }\n  g(): (x: number) => void { return () => {}; }\n}\n";
    let a = find_class(text, "A").unwrap();
    let list = members(text, &a);
    assert_eq!(list[0].ret.as_deref(), Some("{ a: number } | null"));
    assert_eq!(list[1].ret.as_deref(), Some("(x: number) => void"));
}

#[test]
fn javascript_members_without_semicolons_are_told_apart_by_lines() {
    let text = "class A {\n  x = 1\n  y\n  get() { return 1 }\n  static create() {}\n  async run(a, {b, c}, ...more) {}\n}\n";
    let a = find_class(text, "A").unwrap();
    let list = members(text, &a);
    assert_eq!(names(&list), ["x", "y", "get", "create", "run"]);
    assert_eq!(list[2].kind, MemberKind::Method);
    let run = &list[4];
    assert_eq!(run.params.len(), 3);
    assert_eq!(run.params[1].name, None);
    assert!(run.params[2].rest);
    assert_eq!(
        members(
            "class {",
            &ClassDecl {
                name: None,
                base: None,
                start: 0,
                open: 99,
                close: 99
            }
        ),
        []
    );
}

#[test]
fn constructors_static_private_fields_and_computed_names_cannot_be_overridden() {
    let text = "class A {\n  static s() {}\n  private p() {}\n  #q() {}\n  f = 1\n  constructor() {}\n  [k]() {}\n  ok() {}\n  get g() { return 1 }\n}\n";
    let a = find_class(text, "A").unwrap();
    let list = members(text, &a);
    let allowed: Vec<_> = list
        .iter()
        .filter(|m| can_override(m))
        .map(display_name)
        .collect();
    assert_eq!(allowed, ["ok", "get g"]);
}

#[test]
fn overridable_members_skip_what_the_subclass_or_a_closer_base_writes() {
    let text = "abstract class Root {\n  a() {}\n  b() {}\n  abstract c(): void;\n  get v() { return 1 }\n  set v(x) {}\n}\nclass Mid extends Root {\n  b() {}\n  c() {}\n  f(x: string): void;\n  f(x: number): void;\n  f(x: any) {}\n}\nclass Leaf extends Mid {\n  a() {}\n  get v() { return 2 }\n}\n";
    let list = |name: &str| members(text, &find_class(text, name).unwrap());
    let chain = vec![
        ("Mid".to_string(), list("Mid")),
        ("Root".to_string(), list("Root")),
    ];
    let found: Vec<(String, String)> = overridable_members(&list("Leaf"), &chain)
        .into_iter()
        .map(|(class, m)| (class, display_name(&m)))
        .collect();
    let expected = [("Mid", "b"), ("Mid", "c"), ("Mid", "f"), ("Root", "set v")];
    assert_eq!(found, expected.map(|(c, m)| (c.to_string(), m.to_string())));
    // The first signature of an overloaded method.
    let f = overridable_members(&[], &chain)
        .into_iter()
        .find(|(_, m)| m.name == "f")
        .unwrap()
        .1;
    assert_eq!(f.params[0].ty.as_deref(), Some("string"));
}

#[test]
fn display_names_tell_accessors_apart() {
    let text = "class A { get x() { return 1 } set x(v) {} m() {} }";
    assert_eq!(display_name(&member_of(text, "A", "get x")), "get x");
    assert_eq!(display_name(&member_of(text, "A", "set x")), "set x");
    assert_eq!(display_name(&member_of(text, "A", "m")), "m");
}

#[test]
fn param_lists_keep_types_in_typescript_and_only_names_in_javascript() {
    let text = "class A { m(this: A, a: string, b = 2, c?: number, {d}: Opts, ...rest: T[]) {} }";
    let m = member_of(text, "A", "m");
    assert_eq!(
        param_list(&m, true),
        [
            "this: A",
            "a: string",
            "b?",
            "c?: number",
            "arg4: Opts",
            "...rest: T[]"
        ]
    );
    assert_eq!(param_list(&m, false), ["a", "b", "c", "arg4", "...rest"]);
}

#[test]
fn arguments_pass_every_parameter_but_this() {
    let text = "class A { m(this: A, a: string, [x, y]: P, ...rest: T[]) {} }";
    assert_eq!(
        arguments(&member_of(text, "A", "m")),
        ["a", "arg2", "...rest"]
    );
}

#[test]
fn typescript_stubs_keep_the_signature_and_call_super() {
    let text = "class A {\n  protected async load<K>(a: string, b?: number): Promise<void> { }\n  save(x: number): void {}\n  m() {}\n}";
    let load = member_of(text, "A", "load");
    assert_eq!(
        stub(&load, TS, "  "),
        [
            "protected async load<K>(a: string, b?: number): Promise<void> {",
            "  return super.load(a, b);",
            "}"
        ]
    );
    let with_override = StubStyle {
        typed: true,
        override_keyword: true,
    };
    assert_eq!(
        stub(&member_of(text, "A", "save"), with_override, "    "),
        [
            "override save(x: number): void {",
            "    super.save(x);",
            "}"
        ]
    );
    assert_eq!(
        stub(&member_of(text, "A", "m"), TS, "\t"),
        ["m() {", "\treturn super.m();", "}"]
    );
}

#[test]
fn javascript_stubs_have_no_types_and_always_return() {
    let text = "class A {\n  async *walk(node, depth = 0) {}\n  run(a) {}\n}";
    assert_eq!(
        stub(&member_of(text, "A", "walk"), JS, "  "),
        [
            "async *walk(node, depth) {",
            "  yield* super.walk(node, depth);",
            "}"
        ]
    );
    assert_eq!(
        stub(&member_of(text, "A", "run"), JS, "  "),
        ["run(a) {", "  return super.run(a);", "}"]
    );
}

#[test]
fn accessor_abstract_and_quoted_stubs() {
    let text = "abstract class A {\n  get size(): number { return 1 }\n  set size(v: number) {}\n  abstract draw(ctx: Ctx): void;\n  'odd-name'() {}\n}";
    assert_eq!(
        stub(&member_of(text, "A", "get size"), TS, "  "),
        ["get size(): number {", "  return super.size;", "}"]
    );
    assert_eq!(
        stub(&member_of(text, "A", "set size"), TS, "  "),
        ["set size(v: number) {", "  super.size = v;", "}"]
    );
    assert_eq!(
        stub(&member_of(text, "A", "draw"), TS, "  "),
        [
            "draw(ctx: Ctx): void {",
            "  throw new Error(\"Method not implemented.\");",
            "}"
        ]
    );
    assert_eq!(
        stub(&member_of(text, "A", "'odd-name'"), JS, "  ")[1],
        "  return super['odd-name']();"
    );
}

#[test]
fn the_indent_unit_is_a_tab_or_the_smallest_indentation() {
    assert_eq!(indent_unit("class A {\n  m() {\n    x;\n  }\n}"), "  ");
    assert_eq!(indent_unit("class A {\n\tm() {}\n}"), "\t");
    assert_eq!(indent_unit("/**\n * doc\n */\nclass A {}"), "    ");
}

#[test]
fn line_indent_is_the_blank_start_of_the_line() {
    let text = "a\n    b c\n\td";
    assert_eq!(line_indent(text, text.find('c').unwrap()), "    ");
    assert_eq!(line_indent(text, text.find('d').unwrap()), "\t");
    assert_eq!(line_indent(text, 0), "");
}

fn insert(text: &str, cursor_marker: bool) -> String {
    let (text, cursor) = if cursor_marker {
        let at = text.find('|').unwrap();
        (text.replacen('|', "", 1), at)
    } else {
        (text.to_string(), usize::MAX)
    };
    let class = class_at(&text, text.find("class B").unwrap()).unwrap();
    let own = members(&text, &class);
    let stubs = vec![
        vec![
            "f() {".to_string(),
            "  return super.f();".to_string(),
            "}".to_string(),
        ],
        vec![
            "g() {".to_string(),
            "  return super.g();".to_string(),
            "}".to_string(),
        ],
    ];
    let (range, new_text) = insertion(&text, &class, &own, cursor, &stubs, "  ");
    let mut out = text.clone();
    out.replace_range(range, &new_text);
    out
}

#[test]
fn stubs_go_after_the_member_at_the_caret() {
    assert_eq!(
        insert(
            "class B extends A {\n  a() {\n    |x;\n  }\n\n  b() {}\n}\n",
            true
        ),
        "class B extends A {\n  a() {\n    x;\n  }\n\n  f() {\n    return super.f();\n  }\n\n  g() {\n    return super.g();\n  }\n\n  b() {}\n}\n"
    );
    assert_eq!(
        insert("class B extends A {\n  a() {}\n  |\n}\n", true),
        "class B extends A {\n  a() {}\n\n  f() {\n    return super.f();\n  }\n\n  g() {\n    return super.g();\n  }\n  \n}\n"
    );
}

#[test]
fn stubs_go_first_when_the_caret_is_above_the_members() {
    assert_eq!(
        insert("  class B extends A {|\n    a() {}\n  }\n", true),
        "  class B extends A {\n    f() {\n      return super.f();\n    }\n\n    g() {\n      return super.g();\n    }\n\n    a() {}\n  }\n"
    );
}

#[test]
fn stubs_go_last_when_the_caret_is_out_of_the_body_and_fill_an_empty_one() {
    assert_eq!(
        insert("class B extends A {\n  a() {}\n}\n", false),
        "class B extends A {\n  a() {}\n\n  f() {\n    return super.f();\n  }\n\n  g() {\n    return super.g();\n  }\n}\n"
    );
    assert_eq!(
        insert("class B extends A {}\n", false),
        "class B extends A {\n  f() {\n    return super.f();\n  }\n\n  g() {\n    return super.g();\n  }\n}\n"
    );
    assert_eq!(
        insert("class B extends A {\n}\n", false),
        "class B extends A {\n  f() {\n    return super.f();\n  }\n\n  g() {\n    return super.g();\n  }\n}\n"
    );
    assert_eq!(
        insert("class B extends A { a() {} }", false),
        "class B extends A { a() {}\n\n  f() {\n    return super.f();\n  }\n\n  g() {\n    return super.g();\n  }\n}"
    );
}

#[test]
fn jsonc_loses_its_comments_and_trailing_commas_but_not_its_strings() {
    let text = "{\n  // a comment\n  \"a\": \"// not a comment, \\\"quoted\\\"\",\n  /* block */ \"b\": [1, 2,],\n  \"c\": { \"d\": true, /* x */ },\n}";
    let json: serde_json::Value = serde_json::from_str(&strip_jsonc(text)).unwrap();
    assert_eq!(json["a"], "// not a comment, \"quoted\"");
    assert_eq!(json["b"], serde_json::json!([1, 2]));
    assert_eq!(json["c"]["d"], true);
}

#[test]
fn tsconfig_settings_read_no_implicit_override_and_extends() {
    let text = "{\n  // base\n  \"extends\": \"./tsconfig.base.json\",\n  \"compilerOptions\": {\n    \"strict\": true,\n    \"noImplicitOverride\": true,\n  },\n}";
    assert_eq!(
        tsconfig_settings(text),
        (Some(true), vec!["./tsconfig.base.json".to_string()])
    );
    assert_eq!(
        tsconfig_settings(
            "{\"extends\": [\"a\", \"b\"], \"compilerOptions\": {\"noImplicitOverride\": false}}"
        ),
        (Some(false), vec!["a".to_string(), "b".to_string()])
    );
    assert_eq!(tsconfig_settings("{}"), (None, Vec::new()));
    assert_eq!(tsconfig_settings("not json"), (None, Vec::new()));
}
