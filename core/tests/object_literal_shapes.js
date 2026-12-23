function assert(actual, expected) {
    if (!Object.is(actual, expected))
        throw new Error(`expected ${String(expected)}, got ${String(actual)}`);
}

/* Object literals and spreads share the shapes of their fields. What one
   object does to its own must not show in another. */

const names = (o) => Reflect.ownKeys(o).map(String).join();
const make = (i) => ({ a: i, b: i + 1, c: i + 2, d: i + 3, e: i + 4, f: i + 5 });

function each(n, f) { for (let i = 0; i < n; i++) f(i); }

/* the same fields in the same order, with each object's own values */
each(50, (i) => {
    const o = make(i);
    assert(names(o), "a,b,c,d,e,f");
    assert(o.a + o.b + o.c + o.d + o.e + o.f, 6 * i + 15);
});

/* changing one object leaves those made before and after as they are */
each(20, (i) => {
    const before = make(i), o = make(i), after = make(i);
    switch (i % 7) {
    case 0: delete o.c; assert(names(o), "a,b,d,e,f"); break;
    case 1: o.g = 1; assert(names(o), "a,b,c,d,e,f,g"); break;
    case 2: Object.freeze(o); break;
    case 3: Object.defineProperty(o, "b", { get: () => 42 }); assert(o.b, 42); break;
    case 4: Object.setPrototypeOf(o, { z: 9 }); assert(o.z, 9); break;
    case 5: Object.defineProperty(o, "a", { enumerable: false }); assert(Object.keys(o).length, 5); break;
    case 6: Object.preventExtensions(o); break;
    }
    for (const p of [before, after, make(i)]) {
        assert(names(p), "a,b,c,d,e,f");
        assert(p.b, i + 1);
        assert(p.z, undefined);
        assert(Object.isExtensible(p), true);
        p.a = -1;
        assert(p.a, -1);
    }
});

/* a field written twice, indices, computed names, accessors, methods, proto */
each(10, (i) => {
    const dup = { a: 1, b: 2, a: i };
    assert(names(dup), "a,b"); assert(dup.a, i);
    assert(names({ b: 1, 1: 2, a: 3, 0: 4 }), "0,1,b,a");
    const c = { a: i, ["k" + (i % 3)]: 1, b: 2 };
    assert(names(c), "a,k" + (i % 3) + ",b");
    const g = { a: i, get b() { return this.a; }, c() { return 7; }, d: 1 };
    assert(g.b, i); assert(g.c(), 7); assert(names(g), "a,b,c,d");
    const pr = { a: 1, __proto__: { q: i }, b: 2 };
    assert(pr.q, i); assert(names(pr), "a,b");
    assert({ __proto__: null, a: 1, b: 2 }.toString, undefined);
});

/* more fields than are shared */
const big = new Function("i", "return {" + Array.from({ length: 80 }, (_, k) => `p${k}: i + ${k}`).join() + "}");
each(5, (i) => { const o = big(i); assert(Object.keys(o).length, 80); assert(o.p79, i + 79); });

/* spreads */
const sym = Symbol("s");
each(20, (i) => {
    const src = make(i), o = { ...src, a: -1, z: 1 };
    assert(names(o), "a,b,c,d,e,f,z"); assert(o.a, -1); assert(src.a, i); assert(names(src), "a,b,c,d,e,f");
    const copy = { ...src };
    copy.b = "x"; delete copy.c;
    assert(src.b, i + 1); assert(names(src), "a,b,c,d,e,f");
    assert(names({ ...{ b: 1, 2: 1, [sym]: 1, a: 1, 1: 1 } }), "1,2,b,a,Symbol(s)");
    assert(names({ ...{ [sym]: 1, a: 1 } }), "a,Symbol(s)");
    assert(names({ ...{ 4294967294: 1, 4294967293: 2 } }), "4294967293,4294967294");
    let reads = 0;
    const acc = { ...{ get a() { reads++; return i; }, b: 1 } };
    assert(reads, 1); assert(Object.getOwnPropertyDescriptor(acc, "a").value, i);
    const hidden = Object.defineProperty({ a: 1, b: 2 }, "a", { enumerable: false });
    assert(names({ ...hidden }), "b");
    const frozen = { ...Object.freeze({ a: 1, b: 2 }) };
    frozen.a = 5; frozen.c = 6;
    assert(frozen.a, 5); assert(names(frozen), "a,b,c");
    const sealed = { ...Object.preventExtensions({ a: 1 }) };
    sealed.n = 1; assert(sealed.n, 1);
    const nul = { ...Object.assign(Object.create(null), { a: 1 }) };
    assert(Object.getPrototypeOf(nul), Object.prototype); assert(nul.a, 1);
    const inst = { ...new (class { x = i; y = 2; })() };
    assert(Object.getPrototypeOf(inst), Object.prototype); assert(inst.x, i);
    const { a, ...rest } = src;
    assert(names(rest), "b,c,d,e,f"); assert(a, i);
    const del = make(i); delete del.b;
    assert(names({ ...del }), "a,c,d,e,f");
    assert(names({ ...{} }), ""); assert(names({ q: 1, ...src }), "q,a,b,c,d,e,f");
    assert({ ...{ __proto__: { inherited: 1 } } }.inherited, undefined);
});

/* a setter on Object.prototype is not called by a literal or a spread */
Object.defineProperty(Object.prototype, "c", { set() { throw new Error("called"); }, configurable: true });
each(5, (i) => { assert(make(i).c, i + 2); assert({ ...make(i) }.c, i + 2); });
delete Object.prototype.c;
