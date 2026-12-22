use super::*;

const SAMPLE: &str = r#"package com.acme.app

import kotlin.math.max

const val LIMIT = 10
val greeting: String = "hi"

data class Point(val x: Int, var y: Int = 0) {
    val sum get() = x + y

    fun moved(dx: Int): Point {
        val local = x + dx
        return Point(local, y)
    }

    companion object {
        fun origin() = Point(0)
    }
}

enum class Color { RED, GREEN }

interface Shape {
    fun area(): Double
}

fun <T> List<T>.second(): T = this[1]

object Registry : Shape {
    override fun area() = 0.0
}

fun main(args: Array<String>) {
    println(Point(1).moved(2))
}
"#;

#[test]
fn the_structure_lists_classes_functions_and_properties() {
    let found: Vec<(String, ItemKind, usize)> = symbols(SAMPLE)
        .into_iter()
        .map(|s| (s.name, s.kind, s.depth))
        .collect();
    assert_eq!(
        found,
        [
            ("LIMIT".into(), ItemKind::Constant, 0),
            ("greeting".into(), ItemKind::Variable, 0),
            ("Point".into(), ItemKind::Class, 0),
            ("x".into(), ItemKind::Property, 1),
            ("y".into(), ItemKind::Property, 1),
            ("sum".into(), ItemKind::Property, 1),
            ("moved".into(), ItemKind::Method, 1),
            ("Companion".into(), ItemKind::Class, 1),
            ("origin".into(), ItemKind::Method, 2),
            ("Color".into(), ItemKind::Enum, 0),
            ("Shape".into(), ItemKind::Interface, 0),
            ("area".into(), ItemKind::Method, 1),
            ("second".into(), ItemKind::Function, 0),
            ("Registry".into(), ItemKind::Class, 0),
            ("area".into(), ItemKind::Method, 1),
            ("main".into(), ItemKind::Function, 0),
        ]
    );
    let moved = symbols(SAMPLE)
        .into_iter()
        .find(|s| s.name == "moved")
        .expect("moved");
    assert_eq!(moved.detail, "(dx: Int)");
}

#[test]
fn declarations_keep_their_annotations_and_package() {
    let text = "package a.b\n\nclass CalcTest {\n    @Test\n    fun adds() {}\n\n    @org.junit.jupiter.params.ParameterizedTest\n    @ValueSource(ints = [1, 2])\n    fun many(n: Int) {}\n}\n";
    let decls = declarations(text);
    let adds = decls.iter().find(|d| d.name == "adds").expect("adds");
    assert_eq!(adds.annotations, ["Test"]);
    assert_eq!(adds.parents, ["CalcTest"]);
    assert_eq!(adds.namespace, "a.b");
    let many = decls.iter().find(|d| d.name == "many").expect("many");
    assert_eq!(many.annotations, ["ParameterizedTest", "ValueSource"]);
    assert_eq!(test_annotation("ParameterizedTest"), Some(true));
    assert_eq!(package(text), "a.b");
}

#[test]
fn a_name_goes_to_its_declaration_in_the_file() {
    let at = SAMPLE.rfind("moved(2)").expect("call") + 1;
    let found = definition(SAMPLE, at);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].line, 10);
}
