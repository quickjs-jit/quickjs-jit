//! Object literals and spreads share the shapes of their fields (sys patch
//! `0041-object-literal-shapes`): what one object does to its own shape must
//! not show in another, and the engine must free what the cache keeps.

use rquickjs_core::{Context, Runtime};

const SCRIPT: &str = include_str!("object_literal_shapes.js");

#[test]
fn literals_that_share_shapes_stay_apart() {
    let runtime = Runtime::new().unwrap();
    let context = Context::full(&runtime).unwrap();
    // Twice: the second run starts with the shapes the first one kept.
    for _ in 0..2 {
        context.with(|ctx| {
            let source = format!("(() => {{ {SCRIPT} }})()");
            if let Err(error) = ctx.eval::<(), _>(source) {
                panic!("{error}: {:?}", ctx.catch());
            }
        });
        runtime.run_gc();
    }
}

#[test]
fn a_context_frees_the_shapes_its_literals_kept() {
    let runtime = Runtime::new().unwrap();
    let make = || {
        let context = Context::full(&runtime).unwrap();
        context.with(|ctx| {
            ctx.eval::<(), _>("for (let i = 0; i < 100; i++) ({ q1: i, q2: i, q3: i, q4: i, ...{ q5: i, q6: i } })")
                .unwrap()
        });
        drop(context);
        runtime.run_gc();
        runtime.memory_usage().shape_count
    };
    let first = make();
    assert_eq!(make(), first);
}
