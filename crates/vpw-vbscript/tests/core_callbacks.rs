//! Run the web player's actual core.vbs routines with a small script controller.
//! These cases do not need ROM files or an installed PinMAME DLL.

use std::rc::Rc;
use vpw_vbscript::{
    error::Result, interp::Interpreter, object::Host, scripting::Dictionary, value::Value,
};

const CORE: &str = include_str!("../../../web/src/scripts/core.vbs");

struct ScriptHost;

impl Host for ScriptHost {
    fn global(&self, _: &str) -> Option<Value> {
        None
    }

    fn create_object(&self, prog_id: &str) -> Result<Value> {
        assert_eq!(prog_id, "Scripting.Dictionary");
        Ok(Value::Object(Rc::new(Dictionary::new())))
    }
}

fn definition(start: &str, end: &str) -> &'static str {
    let block = &CORE[CORE.find(start).unwrap()..];
    &block[..block.find(end).unwrap() + end.len()]
}

fn timer() -> Interpreter {
    let script = Interpreter::new(Rc::new(ScriptHost));
    script
        .load(
            r#"
        Const conMaxTimers = 16, conTimerPulse = 10, conMaxSwHit = 5
        Dim Controller, queue, trace, InstR, vpmTimerCbArg
        Class SwitchRecorder
            Public Property Let Switch(index, closed)
                If closed Then
                    trace = trace & "+" & index
                Else
                    trace = trace & "-" & index
                End If
            End Property
        End Class
        Set Controller = New SwitchRecorder
    "#,
        )
        .unwrap();
    script
        .load(definition("Class cvpmDictionary", "End Class"))
        .unwrap();
    script
        .load(definition("Class cvpmTimer", "End Class"))
        .unwrap();
    script.load("Set queue = New cvpmTimer").unwrap();
    script
}

#[test]
fn magnet_events_accept_object_and_name_without_changing_the_caller() {
    let script = timer();
    for (start, end) in [
        ("Private vpmMagnetEventTargets", "End Class"),
        ("Private Function vpmCheckEvent", "End Function"),
        ("Private Sub vpmBuildEvent", "\nEnd Sub"),
        ("Private Function vpmIsCollection", "End Function"),
        ("Private Function vpmIsArray", "End Function"),
    ] {
        script.load(definition(start, end)).unwrap();
    }
    script
        .load(
            r#"
        Const conFastTicks = 2
        Class MagnetTrigger
            Public Name, X, Y, Radius, TimerInterval, TimerEnabled
        End Class
        Dim vpmTimer, left, right, first, second, ActiveBall
        Set vpmTimer = queue
        Set ActiveBall = New MagnetTrigger
        Set first = New MagnetTrigger : first.Name = "FirstTrigger"
        Set second = New MagnetTrigger : second.Name = "SecondTrigger"
        Set left = New cvpmMagnet : left.InitMagnet first, 10
        Set right = New cvpmMagnet : right.InitMagnet second, 10
        left.CreateEvents left
        right.CreateEvents "right"
        FirstTrigger_Hit
        trace = UBound(left.Balls) & "," & UBound(right.Balls)
        SecondTrigger_Hit
        FirstTrigger_UnHit
        trace = trace & "," & UBound(left.Balls) & "," & UBound(right.Balls)
        "#,
        )
        .unwrap();
    assert_eq!(
        &*script.get_global("trace").unwrap().to_str().unwrap(),
        "0,-1,-1,0"
    );
}

#[test]
fn stacked_pulses_leave_a_visible_open_interval_even_with_an_instr_table_part() {
    let script = timer();
    script
        .load("queue.PulseSw 12 : queue.PulseSw 12 : queue.PulseSw 13")
        .unwrap();
    for expected in [
        "+12+13",
        "+12+13-12-13",
        "+12+13-12-13+12",
        "+12+13-12-13+12-12",
    ] {
        script.load("queue.Update").unwrap();
        assert_eq!(
            &*script.get_global("trace").unwrap().to_str().unwrap(),
            expected
        );
    }
}

#[test]
fn timer_preserves_object_ids_and_removes_callbacks_before_rescheduling() {
    let script = timer();
    script
        .load(
            r#"
        Sub Record(arg)
            If arg Is Controller Then trace = trace & "A"
            queue.AddTimer 10, GetRef("Finish")
        End Sub
        Sub Finish(arg)
            trace = trace & "B"
        End Sub
        queue.AddTimer2 0, GetRef("Record"), Controller
        queue.PulseSw 8
        queue.Update
        queue.Update
        queue.Update
    "#,
        )
        .unwrap();
    assert_eq!(
        &*script.get_global("trace").unwrap().to_str().unwrap(),
        "A+8-8B"
    );
}

#[test]
fn timer_accepts_boolean_coils_and_gi_and_respects_low_pwm_thresholds() {
    let script = Interpreter::default();
    script
        .load(
            r#"
        Dim Controller, UseSolenoids, UseModSol, GameTime
        Dim GICallback, GICallback2, SolOnAboveZero(68), SolPrevState(68)
        Dim SolCallbackRef(68), SolModCallbackRef(68), coil, level, gi, brightness
        Class TestController
            Public Property Get ChangedSolenoids
                Dim changes(0, 1)
                changes(0, 0) = 7 : changes(0, 1) = level
                ChangedSolenoids = changes
            End Property
            Public Property Get ChangedGIStrings
                Dim changes(0, 1)
                changes(0, 0) = 1 : changes(0, 1) = True
                ChangedGIStrings = changes
            End Property
        End Class
        Sub InitSolCallbacks : End Sub
        Sub CoilChange(enabled) : coil = enabled : End Sub
        Sub Light(index, enabled) : gi = enabled : End Sub
        Sub Intensity(index, amount) : brightness = amount : End Sub
        Set Controller = New TestController
        Set SolCallbackRef(7) = GetRef("CoilChange")
        Set SolModCallbackRef(7) = Nothing
        Set GICallback = GetRef("Light")
        Set GICallback2 = GetRef("Intensity")
        UseSolenoids = 1 : UseModSol = 0 : GameTime = 100 : level = True
    "#,
        )
        .unwrap();
    script
        .load(definition("Sub PinMAMETimer_Timer", "End Sub"))
        .unwrap();
    script.load("PinMAMETimer_Timer").unwrap();
    for name in ["gi", "coil"] {
        assert!(
            matches!(script.get_global(name), Some(Value::Bool(true))),
            "{name}"
        );
    }
    assert_eq!(
        script
            .get_global("brightness")
            .unwrap()
            .to_number()
            .unwrap(),
        1.0
    );
    script
        .load("UseModSol = 2 : level = 10 : PinMAMETimer_Timer")
        .unwrap();
    assert!(matches!(
        script.get_global("coil"),
        Some(Value::Bool(false))
    ));
    script
        .load("SolOnAboveZero(7) = True : PinMAMETimer_Timer")
        .unwrap();
    assert!(matches!(script.get_global("coil"), Some(Value::Bool(true))));
}
