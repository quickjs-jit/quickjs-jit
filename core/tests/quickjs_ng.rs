//! quickjs-ng's own tests for the fixes that sys patches `0044` to `0061` backport from it.
//!
//! The scripts in `quickjs_ng/` are copies of the files of the same name in quickjs-ng's `tests/`.
//! Several of the bugs are reads of freed memory, which only AddressSanitizer reports for certain.

use rquickjs_core::{CatchResultExt, Context, Module, Runtime, TypedArray};

const ASSERT: &str = include_str!("quickjs_ng/assert.js");

/// Runs a test script as a module, with `assert` as a global instead of an import.
fn run(context: &Context, name: &str, source: &str) {
    let source = source
        .lines()
        .map(|line| {
            if line.contains("./assert.js") {
                ""
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    context.with(|ctx| {
        let setup = ASSERT.replace("export ", "") + "globalThis.assert = assert";
        Module::evaluate(ctx.clone(), "assert", setup)
            .and_then(|promise| promise.finish::<()>())
            .catch(&ctx)
            .unwrap_or_else(|error| panic!("assert.js: {error}"));
        Module::evaluate(ctx.clone(), name, source)
            .and_then(|promise| promise.finish::<()>())
            .catch(&ctx)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
    });
}

macro_rules! scripts {
    ($($test:ident: $file:literal;)*) => {$(
        #[test]
        fn $test() {
            let runtime = Runtime::new().unwrap();
            let context = Context::full(&runtime).unwrap();
            run(&context, $file, include_str!(concat!("quickjs_ng/", $file)));
        }
    )*};
}

scripts! {
    map_clear_keeps_iterated_records: "bug1907.js";
    unregister_frees_held_values_last: "finalization-registry-unregister.js";
    regexp_recompiled_during_replace: "regexp-delete-lastindex-recompile.js";
    string_slices_as_atoms: "atom-string-slice.js";
    append_to_an_atom: "atom-string-concat.js";
    async_generator_reentry: "async-generator-reentry.js";
    async_generator_queue: "async-generator-queue.js";
    variable_slot_limit: "var-limit-ignored-failure.js";
    captured_variable_limit: "bug1865.js";
    eval_closure_variable_limit: "eval-closure-var-limit.js";
    eval_in_an_empty_argument_scope: "bug1908.js";
    callsite_hides_internal_functions: "callsite-getfunction.js";
    new_super_is_a_syntax_error: "new-super.js";
}

/// Runs a test script that imports fixtures.
#[cfg(feature = "loader")]
fn run_with_fixtures(name: &str, source: &str, fixtures: &[(&str, &str)]) {
    use rquickjs_core::loader::{BuiltinLoader, BuiltinResolver};

    let mut resolver = BuiltinResolver::default();
    let mut loader = BuiltinLoader::default();
    for (name, source) in fixtures {
        resolver.add_module(*name);
        loader.add_module(*name, *source);
    }
    let runtime = Runtime::new().unwrap();
    runtime.set_loader(resolver, loader);
    let context = Context::full(&runtime).unwrap();
    run(&context, name, source);
}

#[cfg(feature = "loader")]
#[test]
fn modules_requesting_one_that_failed_to_resolve() {
    run_with_fixtures(
        "module-failed-resolution.js",
        include_str!("quickjs_ng/module-failed-resolution.js"),
        &[
            (
                "fixture_failed_resolution_a.js",
                include_str!("quickjs_ng/fixture_failed_resolution_a.js"),
            ),
            (
                "fixture_failed_resolution_b.js",
                include_str!("quickjs_ng/fixture_failed_resolution_b.js"),
            ),
        ],
    );
}

#[cfg(feature = "loader")]
#[test]
fn for_await_using_needs_an_async_function() {
    run_with_fixtures(
        "for-await-using-sync.js",
        include_str!("quickjs_ng/for-await-using-sync.js"),
        &[(
            "fixture_for_await_using_sync.js",
            include_str!("quickjs_ng/fixture_for_await_using_sync.js"),
        )],
    );
}

/// Importing a module again whose cycle failed to resolve frees the modules that are not resolved.
/// A native module that Rust declared is not one of them.
#[cfg(feature = "loader")]
#[test]
fn native_modules_survive_a_failed_import() {
    use rquickjs_core::{
        loader::{BuiltinLoader, BuiltinResolver},
        module::{Declarations, Exports, ModuleDef},
        Ctx, Object, Result,
    };

    struct Native;
    impl ModuleDef for Native {
        fn declare(declarations: &Declarations) -> Result<()> {
            declarations.declare("x")?;
            Ok(())
        }
        fn evaluate<'js>(_: &Ctx<'js>, exports: &Exports<'js>) -> Result<()> {
            exports.export("x", 1)?;
            Ok(())
        }
    }

    let runtime = Runtime::new().unwrap();
    runtime.set_loader(
        BuiltinResolver::default()
            .with_module("a")
            .with_module("b")
            .with_module("native"),
        BuiltinLoader::default()
            .with_module("a", "import 'b'; import 'missing';")
            .with_module("b", "import 'a';"),
    );
    let context = Context::full(&runtime).unwrap();
    context.with(|ctx| {
        Module::declare_def::<Native, _>(ctx.clone(), "native").unwrap();
        let import =
            |name: &str| Module::import(&ctx, name).and_then(|promise| promise.finish::<Object>());
        assert!(import("a").catch(&ctx).is_err());
        assert!(import("b").catch(&ctx).is_err());
        // Looks the module up by name, so that a freed one is missing instead of read.
        let native = import("native").catch(&ctx).unwrap();
        assert_eq!(native.get::<_, i32>("x").unwrap(), 1);
    });
}

/// The reactions that wait for a top-level await outlive the context and its modules. Without the
/// fix, only AddressSanitizer notices.
#[test]
fn context_dropped_during_a_top_level_await() {
    let runtime = Runtime::new().unwrap();
    let context = Context::full(&runtime).unwrap();
    context.with(|ctx| {
        let source = "globalThis.p = new Promise(() => {}); await globalThis.p";
        drop(Module::evaluate(ctx, "pending", source).unwrap());
    });
    drop(context);
    runtime.run_gc();
}

/// A declared or loaded module belongs to its context: nothing is left once that is gone.
#[test]
fn modules_are_freed_with_their_context() {
    let runtime = Runtime::new().unwrap();
    let bytecode = Context::full(&runtime).unwrap().with(|ctx| {
        Module::declare(ctx, "m", "export const x = 1")
            .and_then(|module| module.write(Default::default()))
            .unwrap()
    });
    let allocations_after = |modules: usize| {
        let context = Context::full(&runtime).unwrap();
        context.with(|ctx| {
            for i in 0..modules {
                Module::declare(ctx.clone(), format!("m{i}"), "export const x = 1").unwrap();
                // SAFETY: the bytecode was written by this engine just above.
                let module = unsafe { Module::load(ctx.clone(), &bytecode) }.unwrap();
                let (module, promise) = module.eval().unwrap();
                promise.finish::<()>().unwrap();
                assert_eq!(module.get::<_, i32>("x").unwrap(), 1);
            }
        });
        drop(context);
        runtime.run_gc();
        runtime.memory_usage().malloc_count
    };
    allocations_after(8);
    let few = allocations_after(8);
    let many = allocations_after(64);
    assert_eq!(few, many, "module definitions outlived their context");
}

/// The length of a view that tracks a resizable buffer is the current one.
#[test]
fn length_tracking_typed_array_after_a_resize() {
    let runtime = Runtime::new().unwrap();
    let context = Context::full(&runtime).unwrap();
    context.with(|ctx| {
        let view: TypedArray<u8> = ctx
            .eval(
                "const buffer = new ArrayBuffer(64, { maxByteLength: 1024 });
                 const view = new Uint8Array(buffer); buffer.resize(7); view",
            )
            .unwrap();
        // SAFETY: nothing changes the buffer while the slice is in use.
        assert_eq!(unsafe { view.as_bytes() }.unwrap().len(), 7);
    });
}
