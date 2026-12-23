use super::*;

fn found(name: &str, text: &str) -> Vec<(usize, Kind, String, bool)> {
    let path = Path::new(name);
    find(path, crate::project::language(path), text)
        .into_iter()
        .map(|t| (t.line, t.kind, t.path.join(" > "), t.many))
        .collect()
}

fn one(line: usize, kind: Kind, path: &str, many: bool) -> (usize, Kind, String, bool) {
    (line, kind, path.to_string(), many)
}

#[test]
fn rust_tests_are_in_their_modules() {
    let text = "\
fn main() {}

#[cfg(test)]
mod tests {
    #[test]
    fn adds() {}

    /// A doc comment, then another attribute.
    #[tokio::test]
    #[ignore]
    async fn waits() {}

    #[rstest]
    #[case(1)]
    fn cases(#[case] n: u8) {}

    fn helper() {}
}
";
    assert_eq!(
        found("src/main.rs", text),
        vec![
            one(0, Kind::Main, "main", false),
            one(3, Kind::Suite, "tests", false),
            one(5, Kind::Test, "tests > adds", false),
            one(10, Kind::Test, "tests > waits", false),
            one(14, Kind::Test, "tests > cases", true),
        ]
    );
    // `fn main` of a module is a function as another.
    assert_eq!(found("src/other.rs", "fn main() {}"), vec![]);
}

#[test]
fn javascript_tests_are_in_their_groups() {
    let text = "\
import { describe, it, test } from 'vitest';
describe('math (x)', () => {
  it('adds', () => {});
  it.each([1, 2])('each %s', (n) => {});
  describe.skip(\"inner\", function () { it(`with ${n}`, () => {}); });
});
test.only('it\\'s alone', async () => {});
test.beforeEach('not a test', () => {});
";
    assert_eq!(
        found("a.test.ts", text),
        vec![
            one(1, Kind::Suite, "math (x)", false),
            one(2, Kind::Test, "math (x) > adds", false),
            one(3, Kind::Test, "math (x) > each %s", true),
            one(4, Kind::Suite, "math (x) > inner", false),
            one(4, Kind::Test, "math (x) > inner > with ${n}", true),
            one(6, Kind::Test, "it's alone", false),
        ]
    );
    // `test(…)` of an ordinary file is a call as another.
    assert_eq!(found("a.ts", "test('x', () => {});"), vec![]);
}

#[test]
fn python_tests_and_main() {
    let text = "\
import unittest
class TestMath:
    @pytest.mark.parametrize('n', [1, 5])
    def test_small(self, n):
        pass
    def helper(self):
        pass
class Case(unittest.TestCase):
    def test_it(self):
        pass
def test_alone():
    pass
if __name__ == '__main__':
    unittest.main()
";
    assert_eq!(
        found("test_a.py", text),
        vec![
            one(1, Kind::Suite, "TestMath", false),
            one(3, Kind::Test, "TestMath > test_small", false),
            one(7, Kind::Suite, "Case", false),
            one(8, Kind::Test, "Case > test_it", false),
            one(10, Kind::Test, "test_alone", false),
            one(12, Kind::Main, "__main__", false),
        ]
    );
    assert_eq!(found("app.py", "def test_x():\n    pass\n"), vec![]);
}

#[test]
fn java_tests_and_main() {
    let text = "\
package com.acme;

class AppTest {
    @Test
    void adds() {}

    @ParameterizedTest
    @ValueSource(ints = {1, 2})
    void small(int n) {}

    @Nested
    class Inner {
        @org.junit.jupiter.api.Test
        void deep() {}
    }

    void helper() {}
}
";
    assert_eq!(java_package(text), "com.acme");
    let all = found("AppTest.java", text);
    let names: Vec<(Kind, &str, bool)> = all.iter().map(|t| (t.1, t.2.as_str(), t.3)).collect();
    assert_eq!(
        names,
        vec![
            (Kind::Suite, "AppTest", false),
            (Kind::Test, "AppTest > adds", false),
            (Kind::Test, "AppTest > small", true),
            (Kind::Suite, "AppTest > Inner", false),
            (Kind::Test, "AppTest > Inner > deep", false),
        ]
    );
    let main = "class App {\n    public static void main(String[] args) {}\n}\n";
    assert_eq!(
        found("App.java", main),
        vec![one(1, Kind::Main, "App > main", false)]
    );
}

#[test]
fn go_tests_and_main() {
    let tests = "\
package store

import \"testing\"

func TestAdd(t *testing.T) {}

func TestTable(t *testing.T) {
\tt.Run(\"one\", func(t *testing.T) {})
}

func BenchmarkAdd(b *testing.B) {}

func Testing() {}

func helper() {}
";
    assert_eq!(
        found("store_test.go", tests),
        vec![
            one(4, Kind::Test, "TestAdd", false),
            one(6, Kind::Test, "TestTable", true),
            one(10, Kind::Test, "BenchmarkAdd", false),
        ]
    );
    let program = "package main\n\nfunc main() {}\n";
    assert_eq!(
        found("main.go", program),
        vec![one(2, Kind::Main, "main", false)]
    );
    // `main` of another package is a function as another.
    assert!(found("lib.go", "package lib\n\nfunc main() {}\n").is_empty());
}

#[test]
fn go_test_kinds() {
    assert_eq!(go_test_kind("TestAdd"), Some("Test"));
    assert_eq!(go_test_kind("Test"), Some("Test"));
    assert_eq!(go_test_kind("Test_add"), Some("Test"));
    assert_eq!(go_test_kind("ExampleStore_Add"), Some("Example"));
    assert_eq!(go_test_kind("FuzzParse"), Some("Fuzz"));
    assert_eq!(go_test_kind("Testing"), None);
    assert_eq!(go_test_kind("helper"), None);
}

#[test]
fn kotlin_main_and_tests_are_found() {
    let text = "\
package com.acme

class CalcTest {
    @Test
    fun adds() {}

    @ParameterizedTest
    fun many(n: Int) {}

    fun helper() {}
}

fun main() {
    println(\"hi\")
}
";
    assert_eq!(
        found("CalcTest.kt", text),
        [
            one(2, Kind::Suite, "CalcTest", false),
            one(4, Kind::Test, "CalcTest > adds", false),
            one(7, Kind::Test, "CalcTest > many", true),
            one(12, Kind::Main, "main", false),
        ]
    );
}

#[test]
fn csharp_main_and_tests_are_found() {
    let text = "\
namespace Acme;

public class CalcTests
{
    [Fact]
    public void Adds() {}

    [Theory]
    [InlineData(1)]
    public void Many(int n) {}

    public class Inner
    {
        [Test]
        public void Deep() {}
    }
}

class Program
{
    static void Main(string[] args) {}
}
";
    assert_eq!(
        found("CalcTests.cs", text),
        [
            one(2, Kind::Suite, "CalcTests", false),
            one(5, Kind::Test, "CalcTests > Adds", false),
            one(9, Kind::Test, "CalcTests > Many", true),
            one(11, Kind::Suite, "CalcTests > Inner", false),
            one(14, Kind::Test, "CalcTests > Inner > Deep", false),
            one(20, Kind::Main, "Program > Main", false),
        ]
    );
    let program = "using System;\n\nConsole.WriteLine(\"hi\");\n";
    assert_eq!(
        found("Program.cs", program),
        [one(2, Kind::Main, "Main", false)]
    );
}

#[test]
fn c_and_cpp_have_their_main_and_their_googletest_tests() {
    let program = "\
#include <stdio.h>

static int helper(void) { return 1; }

int
main(int argc, char **argv) {
    return helper();
}
";
    assert_eq!(
        found("hello.c", program),
        vec![one(4, Kind::Main, "main", false)]
    );
    let tests = "\
#include <gtest/gtest.h>

TEST(Math, Adds) {
    EXPECT_EQ(2, 1 + 1);
}

  TEST_F(Fixture, Works) {}
TEST_P(Params, Each) {}
// TEST(Not, Code) in a comment.
TESTING(No, Test) {}
";
    assert_eq!(
        found("math_test.cpp", tests),
        vec![
            one(2, Kind::Test, "Math > Adds", false),
            one(6, Kind::Test, "Fixture > Works", false),
            one(7, Kind::Test, "Params > Each", true),
        ]
    );
    assert_eq!(
        gtest_test("TEST(A, b)"),
        Some(("A".into(), "b".into(), false))
    );
    assert_eq!(gtest_test("TEST(A, b c)"), None);
    assert_eq!(gtest_test("int main()"), None);
}
