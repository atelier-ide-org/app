use super::*;

const SAMPLE: &str = r#"using System;

namespace Acme.Tools
{
    [Serializable]
    public class Calculator<T> : IDisposable where T : class
    {
        public const int Max = 10;
        private readonly int _count = 0;
        public string Name { get; set; } = "calc";
        public int Twice => _count * 2;

        public Calculator(int count) : base()
        {
            var local = count;
        }

        public T Get<U>(U value) where U : struct => default;

        public static void Main(string[] args)
        {
            Console.WriteLine("hi");
        }

        private class Inner { void Run() { } }
    }

    public enum Color { Red, [Obsolete] Green = 2 }

    public interface IShape { double Area(); }

    public record Point(int X, int Y);
}
"#;

#[test]
fn the_structure_lists_namespaces_types_and_members() {
    let found: Vec<(String, ItemKind, usize)> = symbols(SAMPLE)
        .into_iter()
        .map(|s| (s.name, s.kind, s.depth))
        .collect();
    assert_eq!(
        found,
        [
            ("Acme.Tools".into(), ItemKind::Module, 0),
            ("Calculator".into(), ItemKind::Class, 1),
            ("Max".into(), ItemKind::Constant, 2),
            ("_count".into(), ItemKind::Variable, 2),
            ("Name".into(), ItemKind::Property, 2),
            ("Twice".into(), ItemKind::Property, 2),
            ("Calculator".into(), ItemKind::Method, 2),
            ("Get".into(), ItemKind::Method, 2),
            ("Main".into(), ItemKind::Method, 2),
            ("Inner".into(), ItemKind::Class, 2),
            ("Run".into(), ItemKind::Method, 3),
            ("Color".into(), ItemKind::Enum, 1),
            ("Red".into(), ItemKind::Constant, 2),
            ("Green".into(), ItemKind::Constant, 2),
            ("IShape".into(), ItemKind::Interface, 1),
            ("Area".into(), ItemKind::Method, 2),
            ("Point".into(), ItemKind::Class, 1),
        ]
    );
}

#[test]
fn declarations_keep_their_attributes_modifiers_and_namespace() {
    let text = "namespace Acme.Tests;\n\npublic class CalcTests\n{\n    [Fact]\n    public void Adds() {}\n\n    [Theory, InlineData(1)]\n    [Trait(\"a\", \"b\")]\n    public async Task Many(int n) {}\n}\n";
    let decls = declarations(text);
    let adds = decls.iter().find(|d| d.name == "Adds").expect("adds");
    assert_eq!(adds.annotations, ["Fact"]);
    assert_eq!(adds.parents, ["CalcTests"]);
    assert_eq!(adds.namespace, "Acme.Tests");
    assert_eq!(adds.modifiers, ["public"]);
    let many = decls.iter().find(|d| d.name == "Many").expect("many");
    assert_eq!(many.annotations, ["Theory", "InlineData", "Trait"]);
    assert_eq!(many.detail, "(int n)");
    assert_eq!(test_attribute("Theory"), Some(true));
    assert_eq!(test_attribute("Fact"), Some(false));
}

#[test]
fn a_program_without_main_starts_at_its_first_statement() {
    let text = "using System;\n\n[assembly: Foo]\nvar name = args[0];\nConsole.WriteLine(name);\n\nrecord Person(string Name);\n";
    assert_eq!(top_level_statement(text), Some(3));
    let library = "namespace A;\n\npublic class B { void C() { D(); } }\nrecord E(int F);\n";
    assert_eq!(top_level_statement(library), None);
}
