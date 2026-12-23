//! Young collections (sys patch `0063-young-collections`): cyclic garbage that
//! dies young goes without a full collection, and nothing that is still
//! reachable goes with it.
#![cfg(feature = "young-gc")]

use rquickjs_core::{Context, Ctx, Runtime};

fn run(ctx: &Ctx<'_>, source: &str) {
    if let Err(error) = ctx.eval::<(), _>(source) {
        panic!("{error}: {:?}", ctx.catch());
    }
}

fn objects(runtime: &Runtime) -> i64 {
    runtime.memory_usage().obj_count
}

#[test]
fn cycles_that_die_young_go_without_a_full_collection() {
    let runtime = Runtime::new().unwrap();
    // No full collection starts by itself (`usize::MAX` turns off both kinds).
    runtime.set_gc_threshold(usize::MAX - 1);
    let context = Context::full(&runtime).unwrap();
    context.with(|ctx| {
        run(
            &ctx,
            "globalThis.rows = Array.from({ length: 50000 }, (_, id) => ({ id, tags: [id] }))",
        );
    });
    runtime.run_gc();
    let before = objects(&runtime);
    context.with(|ctx| {
        run(
            &ctx,
            "for (let i = 0; i < 200000; i++) { const a = { i }; a.self = a }",
        );
    });
    let left = objects(&runtime) - before;
    assert!(
        left < 50_000,
        "{left} of 200000 dead objects are still there"
    );
    context.with(|ctx| {
        run(
            &ctx,
            "for (let i = 0; i < rows.length; i++)
               if (rows[i].id !== i || rows[i].tags[0] !== i) throw Error(`row ${i}`)",
        );
    });
}

#[test]
fn old_objects_keep_what_they_reach_and_go_with_their_last_owner() {
    let runtime = Runtime::new().unwrap();
    runtime.set_gc_threshold(usize::MAX - 1);
    let context = Context::full(&runtime).unwrap();
    context.with(|ctx| {
        run(
            &ctx,
            "globalThis.churn = () => {
               for (let i = 0; i < 60000; i++) { const a = { i }; a.self = a }
             };
             globalThis.old = { list: [] };",
        );
    });
    runtime.run_gc();
    context.with(|ctx| {
        // Reachable only through an old object, a closure and a grown shape.
        run(
            &ctx,
            "for (let i = 0; i < 100; i++) {
               const node = { i };
               node.get = () => node;
               for (let k = 0; k < 40; k++) node['k' + i + '_' + k] = k;
               old.list.push(node);
             }
             churn(); churn(); churn();
             old.list.forEach((node, i) => {
               if (node.get().i !== i || node['k' + i + '_39'] !== 39) throw Error(`node ${i}`);
             });",
        );
        // The young cycle holds the last reference to an old object.
        run(
            &ctx,
            "globalThis.gone = new WeakRef(old);
             { const a = { old }; a.self = a; }
             old = undefined;",
        );
    });
    context.with(|ctx| {
        run(&ctx, "churn(); churn(); churn();");
        run(
            &ctx,
            "if (gone.deref() !== undefined) throw Error('the old object is still there')",
        );
    });
}

/// Closing a dead generator's frame hands its variables to closures and
/// `arguments` objects made before its body ran. When those are old already,
/// they must go before the memory of what they were just given.
#[test]
fn a_dead_generator_closes_its_variables_into_an_old_object() {
    let runtime = Runtime::new().unwrap();
    let context = Context::full(&runtime).unwrap();
    context.with(|ctx| {
        ctx.eval_with_options::<(), _>(
            "function* first(x) { arguments; x = {}; x.it = yield; yield }
             function* second(x, f = () => x) { x = {}; x.it = yield; x.f = 1; yield }
             for (let pad = 0; pad < 6; pad++) for (let r = 0; r < 100; r++) {
               const keep = [];
               for (let i = 0; i < r % 7; i++) keep.push({ i });
               for (const generator of [first, second]) {
                 let it = generator(0);
                 it.next();
                 for (let i = 0; i < pad; i++) keep.push({ i });
                 it.next(it);
                 it = null;
                 for (let i = 0; i < pad; i++) keep.push([i]);
               }
             }",
            {
                let mut options = rquickjs_core::context::EvalOptions::default();
                options.strict = false;
                options
            },
        )
        .unwrap();
    });
    runtime.run_gc();
}
