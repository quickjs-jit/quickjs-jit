//! What a generator's prologue captures, `arguments` and closures in parameter
//! defaults, keeps the generator alive (sys patch
//! `0043-generator-prologue-captures`): the cycle collector must not free
//! variables that these still read.

use rquickjs_core::{context::EvalOptions, Context, Ctx, FromJs, Runtime};

const SETUP: &str = include_str!("generator_prologue_captures.js");

/// Mapped `arguments` only exist in sloppy mode.
fn eval<'js, T: FromJs<'js>>(ctx: &Ctx<'js>, source: &str) -> T {
    let mut options = EvalOptions::default();
    options.strict = false;
    ctx.eval_with_options(source, options)
        .unwrap_or_else(|error| panic!("{error}: {:?}", ctx.catch()))
}

fn suspended_generators() -> (Runtime, Context) {
    let runtime = Runtime::new().unwrap();
    let context = Context::full(&runtime).unwrap();
    context.with(|ctx| eval::<()>(&ctx, SETUP));
    // An async generator resumes in a job.
    while runtime.execute_pending_job().unwrap() {}
    (runtime, context)
}

#[test]
fn prologue_captures_keep_their_variables() {
    let (runtime, context) = suspended_generators();
    runtime.run_gc();
    context.with(|ctx| {
        for (name, value) in [
            ("syncArguments", "held.syncArguments[0]"),
            ("asyncArguments", "held.asyncArguments[0]"),
            ("syncClosure", "held.syncClosure()"),
            ("asyncClosure", "held.asyncClosure()"),
            ("syncThis", "held.syncThis()"),
            ("asyncThis", "held.asyncThis()"),
        ] {
            let kept: bool = eval(
                &ctx,
                &format!("{value}?.deep?.v === 7 && {value}.it === refs.{name}.deref()"),
            );
            assert!(kept, "{name}: the collector freed a reachable variable");
        }
    });
}

#[test]
fn generators_are_collected_once_nothing_captures_them() {
    let (runtime, context) = suspended_generators();
    context.with(|ctx| eval::<()>(&ctx, "held = null"));
    runtime.run_gc();
    context.with(|ctx| {
        let alive: String = eval(
            &ctx,
            "Object.keys(refs).filter(name => refs[name].deref()).join()",
        );
        assert_eq!(alive, "");
    });
}
