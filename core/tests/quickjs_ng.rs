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

/// Modules from bytecode, `sys` patch `0062`.
#[cfg(feature = "loader")]
mod bytecode {
    use rquickjs_core::{
        loader::{BuiltinResolver, ImportAttributes, Loader},
        qjs, CatchResultExt, Context, Ctx, Error, Module, Object, Result, Runtime,
    };

    #[derive(Clone, Copy)]
    enum Code {
        Source(&'static str),
        /// Loaded as the bytecode of this source.
        Bytecode(&'static str),
    }
    use Code::*;

    /// Loads the listed modules. Others resolve, but fail to load, unless `lenient`.
    struct Modules {
        modules: Vec<(&'static str, Code)>,
        lenient: bool,
    }

    impl Loader for Modules {
        fn load<'js>(
            &mut self,
            ctx: &Ctx<'js>,
            name: &str,
            _: Option<ImportAttributes<'js>>,
        ) -> Result<Module<'js>> {
            match self.modules.iter().find(|(listed, _)| *listed == name) {
                Some((_, Source(source))) => Module::declare(ctx.clone(), name, *source),
                Some((_, Bytecode(source))) => load(ctx, name, source),
                None if self.lenient => Module::declare(ctx.clone(), name, ""),
                None => Err(Error::new_loading(name)),
            }
        }
    }

    fn with_modules<R>(
        loader: impl Loader + 'static,
        test: impl for<'js> FnOnce(Ctx<'js>) -> R,
    ) -> R {
        let resolver = ["a", "b", "c", "dependency", "loaded", "missing"]
            .into_iter()
            .fold(BuiltinResolver::default(), |resolver, name| {
                resolver.with_module(name)
            });
        let runtime = Runtime::new().unwrap();
        runtime.set_loader(resolver, loader);
        Context::full(&runtime).unwrap().with(test)
    }

    /// Compiles `source` in a runtime of its own and loads the bytecode.
    fn load<'js>(ctx: &Ctx<'js>, name: &str, source: &str) -> Result<Module<'js>> {
        let lenient = Modules {
            modules: vec![],
            lenient: true,
        };
        let bytecode = with_modules(lenient, |ctx| {
            Module::declare(ctx, name, source)
                .and_then(|module| module.write(Default::default()))
                .unwrap()
        });
        // SAFETY: the bytecode was written by this engine just above.
        unsafe { Module::load(ctx.clone(), &bytecode) }
    }

    /// Imports a module and returns its `x`, or the message of the error.
    fn import_x(ctx: &Ctx<'_>, name: &str) -> std::result::Result<i32, String> {
        Module::import(ctx, name)
            .and_then(|promise| promise.finish::<Object>())
            .and_then(|namespace| namespace.get("x"))
            .catch(ctx)
            .map_err(|error| error.to_string())
    }

    /// Runs `test` in a context with `modules`.
    fn run(modules: &[(&'static str, Code)], test: impl for<'js> FnOnce(Ctx<'js>)) {
        let modules = modules.to_vec();
        with_modules(
            Modules {
                modules,
                lenient: false,
            },
            test,
        );
    }

    /// `b` is left behind when `a` fails; importing it fails to resolve, and that frees the modules
    /// that are not resolved.
    const FAILING_CYCLE: [(&str, Code); 3] = [
        ("a", Source("import 'b'; import 'missing';")),
        ("b", Source("import 'a';")),
        ("dependency", Source("")),
    ];

    fn fail_to_resolve(ctx: &Ctx<'_>) {
        import_x(ctx, "a").unwrap_err();
        import_x(ctx, "b").unwrap_err();
    }

    #[test]
    fn loaded_module_survives_a_failed_import() {
        for keep in [true, false] {
            run(&FAILING_CYCLE, |ctx| {
                let source = "import 'dependency'; export const x = 1;";
                let module = load(&ctx, "loaded", source).unwrap();
                let module = keep.then_some(module);
                fail_to_resolve(&ctx);
                if let Some(module) = module {
                    assert_eq!(module.name::<String>().unwrap(), "loaded");
                    let (module, promise) = module.eval().catch(&ctx).unwrap();
                    promise.finish::<()>().catch(&ctx).unwrap();
                    assert_eq!(module.get::<_, i32>("x").unwrap(), 1);
                }
                assert_eq!(import_x(&ctx, "loaded").unwrap(), 1);
            });
        }
    }

    #[test]
    fn module_in_a_top_level_await_survives_a_failed_import() {
        run(&FAILING_CYCLE, |ctx| {
            let source = "await new Promise((resolve) => { globalThis.resume = resolve; });
                export const x = 1;";
            let (module, promise) = load(&ctx, "loaded", source).unwrap().eval().unwrap();
            fail_to_resolve(&ctx);
            ctx.eval::<(), _>("resume()").unwrap();
            promise.finish::<()>().catch(&ctx).unwrap();
            assert_eq!(module.get::<_, i32>("x").unwrap(), 1);
        });
    }

    /// The module that a C library or another foreign loader creates is not resolved.
    #[test]
    fn module_from_a_load_function_survives_a_failed_import() {
        unsafe extern "C" fn init(ctx: *mut qjs::JSContext, module: *mut qjs::JSModuleDef) -> i32 {
            qjs::JS_SetModuleExport(
                ctx,
                module,
                c"x".as_ptr(),
                qjs::JS_MKVAL(qjs::JS_TAG_INT, 1),
            )
        }
        unsafe extern "C" fn load(
            ctx: *mut qjs::JSContext,
            name: *const qjs::c_char,
        ) -> *mut qjs::JSModuleDef {
            let module = qjs::JS_NewCModule(ctx, name, Some(init));
            qjs::JS_AddModuleExport(ctx, module, c"x".as_ptr());
            module
        }
        run(&FAILING_CYCLE, |ctx| {
            // SAFETY: `load` returns a new module of the context.
            unsafe { Module::from_load_fn(ctx.clone(), "loaded", load) }.unwrap();
            fail_to_resolve(&ctx);
            assert_eq!(import_x(&ctx, "loaded").unwrap(), 1);
        });
    }

    /// `b` is compiled while the imports of `a` are being read.
    #[test]
    fn import_cycle() {
        for b in [Source as fn(_) -> _, Bytecode] {
            let modules = [
                (
                    "a",
                    Bytecode(
                        "import { y } from 'b'; import { z } from 'c'; export const x = y + z;",
                    ),
                ),
                ("b", b("import 'a'; export const y = 1;")),
                ("c", b("import 'a'; import 'b'; export const z = 2;")),
            ];
            run(&modules, |ctx| {
                assert_eq!(import_x(&ctx, "a").unwrap(), 3);
            });
        }
    }

    /// A loader that evaluates a module which imports the one being loaded gets an error.
    #[test]
    fn evaluation_during_the_load_of_an_import() {
        struct Evaluating(Modules);
        impl Loader for Evaluating {
            fn load<'js>(
                &mut self,
                ctx: &Ctx<'js>,
                name: &str,
                attributes: Option<ImportAttributes<'js>>,
            ) -> Result<Module<'js>> {
                if name == "b" || name == "c" {
                    let error = Module::evaluate(ctx.clone(), "importer", "import 'a';")
                        .catch(ctx)
                        .unwrap_err();
                    assert!(error.to_string().contains("still being loaded"), "{error}");
                }
                self.0.load(ctx, name, attributes)
            }
        }
        for a in [Source as fn(_) -> _, Bytecode] {
            let source = "import { y } from 'b'; import { z } from 'c'; export const x = y + z;";
            let modules = Modules {
                modules: vec![
                    ("a", a(source)),
                    ("b", Source("export const y = 1;")),
                    ("c", Source("export const z = 2;")),
                ],
                lenient: false,
            };
            with_modules(Evaluating(modules), |ctx| {
                assert_eq!(import_x(&ctx, "a").unwrap(), 3);
            });
        }
    }

    /// `b` stays behind when its import `a` fails to load. It must not keep pointing to `a`.
    #[test]
    fn import_cycle_that_fails_to_load() {
        for b in [Source as fn(_) -> _, Bytecode] {
            let modules = [
                ("a", Bytecode("import 'b'; import 'missing';")),
                ("b", b("import 'a'; export const x = 1;")),
                ("c", Bytecode("import 'b';")),
            ];
            run(&modules, |ctx| {
                for name in ["a", "c", "b", "c", "a"] {
                    let error = import_x(&ctx, name).unwrap_err();
                    assert!(error.contains("missing"), "{name}: {error}");
                }
                // Loading `c` while only `b` is left behind.
                let error = load(&ctx, "loaded", "import 'b';").catch(&ctx).unwrap_err();
                assert!(error.to_string().contains("missing"), "{error}");
            });
        }
    }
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
