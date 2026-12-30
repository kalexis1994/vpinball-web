//! Argument binding cases checked against Windows VBScript.

use std::rc::Rc;
use vpw_vbscript::{error::Result, interp::Interpreter, object::Object, value::Value};

fn number(script: &Interpreter, name: &str) -> f64 {
    script.get_global(name).unwrap().to_number().unwrap()
}

#[test]
fn short_and_long_signatures_keep_their_scope_and_argument_aliases() {
    let script = Interpreter::default();
    script
        .load(
            r#"
        Option Explicit
        Const amount = 100
        Dim total, source, nested, missing
        Sub Small(ByRef count, ByVal amount, optionalValue)
            Dim COUNT
            Execute "count = COUNT + amount"
            AMOUNT = 9
            missing = IsEmpty(optionalValue)
        End Sub
        Sub Many(a, b, c, d, e, f, ByRef Count)
            Count = Count + a + b + c + d + e + f
        End Sub
        Function Sum(n)
            If n = 0 Then Sum = 0 Else Sum = n + Sum(n - 1)
        End Function
        total = 1
        source = 3
        Small total, source
        Many 1, 2, 3, 4, 5, 6, total
        nested = Sum(5)
    "#,
        )
        .unwrap();
    assert_eq!(number(&script, "source"), 3.);
    assert_eq!(number(&script, "amount"), 100.);
    assert_eq!(number(&script, "total"), 25.);
    assert_eq!(number(&script, "nested"), 15.);
    assert!(script.get_global("missing").unwrap().to_bool().unwrap());
}

#[test]
fn parentheses_group_the_argument_unless_they_belong_to_call() {
    let script = Interpreter::default();
    script
        .load(
            r#"
        Sub Change(ByRef x)
            x = 25
        End Sub
        Sub Both(x, y)
            x = 2
            y = 3
        End Sub
        Dim a, b, c, d, e, f
        a = 1 : b = 1 : c = 1 : d = 1 : e = 1 : f = 1
        Change (a)
        Change(b)
        Call Change((c))
        Call Change(d)
        Both (e), f
        Change implicit
        Const limit = 37
        Change limit
    "#,
        )
        .unwrap();
    for (name, value) in [
        ("a", 1),
        ("b", 1),
        ("c", 1),
        ("d", 25),
        ("e", 1),
        ("f", 3),
        ("implicit", 25),
        ("limit", 37),
    ] {
        assert_eq!(number(&script, name), f64::from(value), "{name}");
    }
}

#[test]
fn named_default_and_with_calls_share_the_callers_storage() {
    let script = Interpreter::default();
    script
        .load(
            r#"
        Class Counter
            Public Sub Add(ByRef n, ByVal amount)
                n = n + amount
                amount = 99
            End Sub
            Public Default Function Increment(n)
                n = n + 1
                Increment = n
            End Function
        End Class
        Dim obj, n, amount, result
        Set obj = New Counter
        n = 10 : amount = 3
        obj.Add n, amount
        With obj
            Call .Add(n, amount)
        End With
        result = obj(n)
    "#,
        )
        .unwrap();
    assert_eq!(number(&script, "n"), 17.0);
    assert_eq!(number(&script, "result"), 17.0);
    assert_eq!(number(&script, "amount"), 3.0);
}

#[test]
fn array_element_aliases_remain_live_through_nested_calls_and_getref() {
    let script = Interpreter::default();
    script
        .load(
            r#"
        Dim a(2, 2), count, handler, result
        count = 0
        Function NextIndex()
            count = count + 1
            NextIndex = count
        End Function
        Sub Change(x, y)
            x = 17
            y = y + a(1, 2)
        End Sub
        Sub Forward(ByRef target)
            Change target, target
        End Sub
        Set handler = GetRef("Forward")
        Call handler(a(NextIndex(), 2))
        Forward (a(1, 2))
        result = a(1, 2)
    "#,
        )
        .unwrap();
    assert_eq!(number(&script, "count"), 1.0);
    assert_eq!(number(&script, "result"), 34.0);
}

#[test]
fn active_element_references_lock_only_their_own_array_until_return() {
    let script = Interpreter::default();
    script
        .load(
            r#"
        Dim a(), b(), resizeError, eraseError, result, size
        ReDim a(3)
        Sub Resize()
            On Error Resume Next
            ReDim Preserve a(4)
            resizeError = Err.Number
            Err.Clear
            Erase a
            eraseError = Err.Number
        End Sub
        Sub Update(x)
            ReDim b(4)
            Resize
            x = 42
        End Sub
        Update a(2)
        ReDim Preserve a(5)
        result = a(2)
        size = UBound(a)
    "#,
        )
        .unwrap();
    assert_eq!(number(&script, "resizeError"), 10.0);
    assert_eq!(number(&script, "eraseError"), 10.0);
    assert_eq!(number(&script, "result"), 42.0);
    assert_eq!(number(&script, "size"), 5.0);
}

struct InputOnly;

impl Object for InputOnly {
    fn type_name(&self) -> &'static str {
        "InputOnly"
    }

    fn get(&self, _: &str, args: &[Value]) -> Result<Value> {
        Ok(Value::Long(args[0].to_int()?))
    }
}

#[test]
fn plugin_integer_conversion_does_not_round_the_callers_input() {
    let script = Interpreter::default();
    script.set_global("plugin", Value::Object(Rc::new(InputOnly)));
    script
        .load("Dim x, y : x = 1.6 : y = plugin.Convert(x)")
        .unwrap();
    assert_eq!(number(&script, "x"), 1.6);
    assert_eq!(number(&script, "y"), 2.0);
}
